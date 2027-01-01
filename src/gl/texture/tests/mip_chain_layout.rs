// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! mip chain layout.

use super::*;

#[test]
fn pot_texture_lays_out_its_whole_chain() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 8, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    /* 8x4 (128 bytes), 4x2 (32), 2x1 (8), 1x1 */
    assert_eq!(t.chain_levels, 4);
    assert_eq!(t.levels, 1, "only the base level has texels");
    assert_eq!(t.level_off[..4], [0, 128, 160, 168]);
    /* the 1x1 level above a wider base is one texel: the TPU walks a
     * 1-wide level at its own width, not at the pair pitch */
    assert_eq!(t.mem.size, 168 + 4);
}

#[test]
fn pot_1x1_texture_has_a_single_level() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels, t.level_off[0]), (1, 1, 0));
}

#[test]
fn pot_4096_wide_chain_has_13_levels() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4096, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(t.chain_levels as usize, CAP_MIP_LEVELS);
    /* 4 * (4096 + 2048 + ... + 2) bytes precede the 1x1 level */
    assert_eq!(t.level_off[12], 4 * (8192 - 2));
    assert_eq!(t.level_off[1], 4 * 4096);
}

#[test]
fn a_level_past_max_texture_size_is_invalid_value() {
    /* GL_MAX_TEXTURE_SIZE is 4096 (glGetIntegerv), and 4096 is the
     * largest chain CAP_MIP_LEVELS holds */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 8192, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(gl.ctx().objs().textures[name as usize].width, 0);
    assert_eq!(gl.live_allocs(), 1, "nothing was allocated");
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 1, 8192) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn npot_texture_has_no_chain() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 6, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels), (1, 1));
    assert_eq!(t.mem.size, 6 * 4 * 4);
    /* one NPOT dimension is enough */
    tex_image(0, 8, 3, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.ctx().objs().textures[name as usize].chain_levels, 1);
}

#[test]
fn tex_image_level_1_lands_behind_level_0() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let l1: Vec<u8> = (101..=116).collect();
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &l1);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[64..80], l1[..]);
    assert_eq!(gl.ctx().objs().textures[name as usize].levels, 2);
    tex_image(2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[201, 202, 203, 204]);
    assert_eq!(storage(&gl, name)[80..84], [201, 202, 203, 204]);
    assert_eq!(gl.ctx().objs().textures[name as usize].levels, 3);
}

#[test]
fn tex_image_level_upload_does_not_reallocate() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    gl.mem_events();
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.mem_events(), []);
}

/// `backend::texture_uploaded` is called after the GL core's own store,
/// once per upload, with the box and the stamp before the write; with the
/// caller's pointer and the row pitch after GL_UNPACK_ROW_LENGTH and
/// GL_UNPACK_ALIGNMENT (`src_row_bytes`) only when the caller's rows ARE the
/// stored texels (GL_RGBA / GL_UNSIGNED_BYTE into RGBA8), with no rows for a
/// conversion (LUMINANCE, BGRA_EXT); never for a NULL upload or a cube face.
#[test]
fn the_upload_hook_sees_the_callers_rgba_rows_and_no_converted_ones() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    let px = ramp(16);
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &px);
    let up = gl.uploads();
    assert_eq!(up.len(), 1);
    assert_eq!((up[0].level, up[0].rect, up[0].stride), (0, [0, 0, 4, 4], 16));
    assert_eq!(up[0].src, px.as_ptr() as usize, "the caller's own rows, not the storage");
    assert_eq!(up[0].first_row, px[..16]);
    assert_eq!(up[0].b.content_gen, gl.ctx().objs_ref().textures[name as usize].content_gen);
    let gen0 = up[0].b.content_gen;
    /* a sub-box, 3 texels a row at alignment 8: 16 bytes, not 12 */
    let sub = ramp(8);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 8) };
    tex_sub_image(0, 1, 2, 3, 2, GL_RGBA, &sub);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 4) };
    let up = gl.uploads();
    assert_eq!((up.len(), up[0].rect, up[0].stride), (1, [1, 2, 3, 2], 16));
    /* the key names the texels AFTER this write: a copy filed under the
     * old stamp would be found by no draw, one filed under the new stamp
     * with stale texels would be drawn */
    let gen1 = gl.ctx().objs_ref().textures[name as usize].content_gen;
    assert_eq!(up[0].b.content_gen, gen1);
    assert_ne!(gen1, gen0);
    assert_eq!(up[0].prev_gen, gen0, "a copy of the stamp before lacks this box alone");
    /* not the stored bytes: the box without rows */
    tex_image(0, 4, 4, GL_LUMINANCE, GL_UNSIGNED_BYTE, &ramp(4)[..16]);
    tex_image(0, 4, 4, GL_BGRA_EXT, GL_UNSIGNED_BYTE, &px);
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, &px[..32]);
    let up = gl.uploads();
    assert_eq!(up.len(), 3);
    assert!(up.iter().all(|u| (u.src, u.stride, u.rect) == (0, 0, [0, 0, 4, 4])), "a conversion hands no rows");
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.uploads().is_empty(), "a NULL upload writes no texels");
    /* an XRGB8888 image stores B,G,R,X: RGBA rows are swapped on the way */
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_XRGB8888), 0);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.uploads().is_empty(), "an XRGB image's storage is not the caller's bytes");
    /* an RGBA8888 image: the bytes are the caller's, the stamp is 0 (an
     * EGLImage's texels are never cached), and the backend is told both */
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    let up = gl.uploads();
    assert_eq!((up.len(), up[0].b.content_gen), (1, 0));
    /* a cube face: RGBA / UNSIGNED_BYTE, but not a 2D level */
    let mut cube: GLuint = 0;
    // SAFETY: valid out pointer; `px` holds a 4x4 RGBA image.
    unsafe {
        glGenTextures(1, &mut cube);
        glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.uploads().is_empty(), "a cube face is not a 2D texture");
    // SAFETY: valid names.
    unsafe {
        glDeleteTextures(1, &name);
        glDeleteTextures(1, &cube);
    }
}

/// The texel write stamp (`GlTexture::content_gen`, passed to the
/// backend as `GlesTextureBind::content_gen`): a new, non-zero value at
/// every CPU write entry point, so a backend keeping a copy of the texels
/// keyed on it makes the copy again; 0 for storage an EGLImage shares,
/// which no backend may keep a copy of.
#[test]
fn the_texel_stamp_moves_at_every_cpu_write_and_is_zero_for_an_eglimage() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    let gen = || gl.ctx().objs_ref().textures[name as usize].content_gen;
    let mut seen = std::vec::Vec::new();
    let mut step = |what: &str, g: u32| {
        assert_ne!(g, 0, "{what}: a written texture is stamped");
        assert!(!seen.contains(&g), "{what}: a new stamp ({g}), not one of {seen:?}");
        seen.push(g);
    };
    assert_eq!(gen(), 0, "no texels yet");
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    step("a fresh glTexImage2D", gen());
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    step("glTexImage2D over kept storage", gen());
    tex_sub_image(0, 1, 1, 2, 2, GL_RGBA, &ramp(4));
    step("glTexSubImage2D", gen());
    // SAFETY: plain GL calls on the bound texture.
    unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 2, 2) };
    step("glCopyTexSubImage2D", gen());
    // SAFETY: as above.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    step("glGenerateMipmap", gen());
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    step("glCompressedTexImage2D", gen());
    let b = blocks(1, 8);
    // SAFETY: as above, 8 bytes for one block.
    unsafe { glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 4, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b)) };
    step("glCompressedTexSubImage2D", gen());
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    assert_eq!(gen(), 0, "an EGLImage's storage has no stamp");
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gen(), 0, "a write into an EGLImage's storage leaves it unstamped");
    // SAFETY: one valid name, freed while the context is live.
    unsafe { glDeleteTextures(1, &name) };
}

#[test]
fn tex_image_level_keeps_the_base_format() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(1, 1, 1, GL_LUMINANCE, GL_UNSIGNED_BYTE, &[7]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.format, t.width, t.height), (GL_RGBA, 2, 2));
    assert_eq!(storage(&gl, name)[16..20], [7, 7, 7, 255]);
}

/// A level whose size is not the chain's for that level is no error in
/// ES 2.0 (3.7.1 has none for it) or ES 3.0: it is recorded, gets no
/// storage, and the texture is incomplete under a mipmap filter
/// (`draw::incomplete_reason`). This pinned GL_INVALID_VALUE until
/// 2026-09-24, which failed dEQP texture.completeness's
/// not_positive_level_0 on the error alone.
#[test]
fn tex_image_level_of_the_wrong_size_is_recorded_not_an_error() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(1, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    assert_eq!(gl.error(), GL_NO_ERROR);
    tex_image(1, 2, 1, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(2));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.levels, t.level_defined, t.level_bad), (1, 0b11, 0b10), "level 1 recorded as not fitting");
    /* the right size takes its place */
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.levels, t.level_defined, t.level_bad), (2, 0b11, 0));
}

/// A 1x1 image past the chain's last level is ignored (ES 2.0 3.7.10
/// ignores levels past q), with no error. Pinned GL_INVALID_VALUE until
/// 2026-09-24 (dEQP texture.completeness.2d.extra_level).
#[test]
fn tex_image_level_beyond_the_chain_is_ignored() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(3, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(1));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[name as usize];
    assert_eq!((t.levels, t.level_defined, t.level_bad), (1, 0b1, 0), "not part of the chain");
}

/// glTexImage3D's limits and pairings (ES 3.0 3.8.3; dEQP-GLES3
/// negative_api.texture.teximage3d, _max_level,
/// _max_width_height_depth): a 3D image has 9 levels of up to 256 a
/// side, an array up to 4096 a side and 256 layers, an unsized internal
/// format names `format`'s base, and a depth format has no 3D image.
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_image_3d_limits_and_pairings() {
    let gl = TestGl::new(4, 4);
    let mut n: GLuint = 0;
    let null = core::ptr::null();
    // SAFETY: plain GL calls; `n` is one name; no pixels are read.
    unsafe {
        glGenTextures(1, &mut n);
        glBindTexture(GL_TEXTURE_3D, n);
        glTexImage3D(GL_TEXTURE_3D, 9, GL_RGB as GLint, 1, 1, 1, 0, GL_RGB, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "level 9 of a 3D image");
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA as GLint, 257, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "a 3D side past 256");
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGB as GLint, 1, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "RGB internal format with RGBA data");
        glTexImage3D(GL_TEXTURE_3D, 0, 0, 1, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "no such internal format");
        glTexImage3D(
            GL_TEXTURE_3D,
            0,
            GL_DEPTH_COMPONENT as GLint,
            1,
            1,
            1,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            null,
        );
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no 3D depth image");
        let mut arr: GLuint = 0;
        glGenTextures(1, &mut arr);
        glBindTexture(GL_TEXTURE_2D_ARRAY, arr);
        glTexImage3D(GL_TEXTURE_2D_ARRAY, 13, GL_RGB as GLint, 1, 1, 1, 0, GL_RGB, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA as GLint, 1, 1, 257, 0, GL_RGBA, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "257 layers");
        glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA as GLint, 4097, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "a side past 4096");
    }
}

/// The compressed 3D entry points check their arguments before saying
/// the storage does not exist (ES 3.0 3.8.6; dEQP-GLES3
/// negative_api.texture.compressedtex*image3d*), and
/// glCompressedTexSubImage2D takes a cube face and refuses a level past
/// any chain with GL_INVALID_VALUE (compressedtexsubimage2d_max_level).
/// Every one was GL_INVALID_OPERATION or GL_INVALID_ENUM until 2026-09-24.
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn compressed_3d_and_cube_sub_image_arguments_come_first() {
    let gl = TestGl::new(4, 4);
    let etc2 = GL_COMPRESSED_RGBA8_ETC2_EAC;
    let null = core::ptr::null();
    // SAFETY: plain GL calls; no data is read.
    unsafe {
        glCompressedTexImage3D(0, 0, etc2, 0, 0, 0, 0, 0, null);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "the target");
        glCompressedTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA8, 0, 0, 0, 0, 0, null);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not a compressed format");
        glCompressedTexImage3D(GL_TEXTURE_2D_ARRAY, -1, etc2, 0, 0, 0, 0, 0, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "the level");
        glCompressedTexImage3D(GL_TEXTURE_2D_ARRAY, 0, etc2, 0, 0, 0, 1, 0, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "the border");
        glCompressedTexImage3D(GL_TEXTURE_3D, 0, etc2, 4, 4, 1, 0, 16, null);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "ETC2 has no 3D form");
        glCompressedTexImage3D(GL_TEXTURE_2D_ARRAY, 0, etc2, 4, 4, 1, 0, 16, null);
        assert_eq!(gl.error(), GL_NO_ERROR, "a compressed 2D array (GL_INVALID_OPERATION until 2026-09-24)");
        glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, -4, 0, 0, 4, 4, 1, etc2, 16, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "the offset");
        glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 0, 4, 4, 1, etc2, 16, null);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glCompressedTexSubImage3D(GL_TEXTURE_3D, 0, 0, 0, 0, 4, 4, 1, etc2, 16, null);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no ETC2 3D texture to write");
        let mut cube: GLuint = 0;
        glGenTextures(1, &mut cube);
        glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        glCompressedTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 13, 0, 0, 0, 0, etc2, 0, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "level 13 on a face");
        glCompressedTexSubImage2D(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z, -1, 0, 0, 0, 0, etc2, 0, null);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCompressedTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 0, 0, 0, 0, 0, etc2, 0, null);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no compressed storage on the face");
    }
}

/// glCopyTexImage2D takes ES 3.0's sized names (3.8.5), and a 3D image's
/// level cap holds for glCopyTexSubImage3D (dEQP-GLES3 negative_api.
/// texture.copyteximage2d_incomplete_framebuffer, copytexsubimage3d_max_level).
#[test]
fn copy_tex_image_takes_sized_formats_and_the_3d_level_cap_holds() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls; the default framebuffer is complete.
    unsafe {
        glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 0, 0, 2, 2, 0);
        assert_eq!(gl.error(), GL_NO_ERROR, "a sized internal format");
        let t = &gl.ctx().objs_ref().textures[name as usize];
        assert_eq!((t.width, t.height), (2, 2));
    }
    /* a 3D texture is ES 3.0's: the ES 2.0 surface cannot bind one */
    #[cfg(not(feature = "report-es2"))]
    // SAFETY: plain GL calls; no pixels are read.
    unsafe {
        let mut n: GLuint = 0;
        glGenTextures(1, &mut n);
        glBindTexture(GL_TEXTURE_3D, n);
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA as GLint, 4, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glCopyTexSubImage3D(GL_TEXTURE_3D, 9, 0, 0, 0, 0, 0, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "level 9 of a 3D image");
    }
}

/// ES 2.0 3.7.1 without GL_OES_texture_npot: a level above 0 that is not
/// a power of two is GL_INVALID_VALUE (NPOT_RESTRICTED; dEQP
/// texture.completeness's npot_size expects GL_NO_ERROR, since the
/// extension is listed). With the extension, as in ES
/// 3.0, the level is accepted: on this PowerVR-shaped mock it lays the
/// chain out as the 8x8 one (`pot_chain_layout`) and its texels land at
/// level 1's power-of-two pitch; one of another size than GL's chain is
/// recorded as not fitting. Pinned GL_INVALID_VALUE for both versions
/// until 2026-09-24; recorded and not held on the PowerVR until
/// 2026-10-08.
#[test]
fn tex_image_level_on_npot_texture_follows_the_version() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 6, 6, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(1, 3, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(9));
    if NPOT_RESTRICTED {
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    } else {
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = &gl.ctx().objs().textures[name as usize];
        assert_eq!((t.level_defined, t.level_bad, t.chain_levels), (0b11, 0, 3), "GL's level 1, held");
        assert!(t.pot_chain);
        assert_eq!((t.level_off[1], t.level_pitch_at(1)), (8 * 8 * 4, 4), "level 1 of the 8x8 chain");
        let s = storage(&gl, name);
        let l1 = t.level_off[1] as usize;
        for y in 0..3 {
            assert_eq!(s[l1 + y * 16..l1 + y * 16 + 12], ramp(9)[y * 12..y * 12 + 12], "level 1 row {y}");
        }
        tex_image(2, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = &gl.ctx().objs().textures[name as usize];
        assert_eq!((t.level_defined, t.level_bad), (0b111, 0b100), "2x2 is not level 2 of 6x6 (1x1)");
    }
}

#[test]
fn respecifying_level_0_resets_the_level_count() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (1, 2));
    assert_eq!(t.level_off[..2], [0, 16]);
}
