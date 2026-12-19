// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the errors GL ES 2.0 names, as dEQP-GLES2 negative_api asks for them. Each test says which case body it mirrors; the group is tests/negative_api (functional.negative_api.texture.*)..

use super::*;

/// `teximage2d_invalid_internalformat`: an internal format this GL does
/// not name is GL_INVALID_VALUE -- not GL_INVALID_OPERATION, which is
/// what a lookup failure further down would have reported.
#[test]
#[cfg(feature = "report-es2")]
fn the_es2_surface_refuses_the_sized_names_no_extension_of_its_claims() {
    /* GL_EXTENSIONS names GL_OES_required_internalformat and
     * GL_EXT_texture_rg, so the sized names those cover are taken. It
     * does NOT name GL_EXT_sRGB or GL_OES_texture_float -- the sRGB
     * class is ES 3.0's alone (docs/es3/srgb.md), and GL_RGBA32F would
     * be stored as halves -- so those names are refused rather than accepted and then
     * reported as a complete framebuffer. dEQP's fbo.completeness reads
     * the second as a texture format this GL does not have. */
    let gl = TestGl::new(8, 8);
    let t = bind_new(GL_TEXTURE_2D);
    let _ = t;
    /* the float names with the extension's GL_HALF_FLOAT_OES: with ES 3.0's
     * GL_HALF_FLOAT or GL_FLOAT the type is refused first, GL_INVALID_ENUM
     * (`es3_only_pixel_type`) */
    const GL_HALF_FLOAT_OES: GLenum = 0x8D61;
    for (internal, format, type_, want) in [
        (GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, GL_INVALID_VALUE),
        (GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE, GL_INVALID_VALUE),
        (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT_OES, GL_INVALID_VALUE),
        (GL_R16F, GL_RED, GL_HALF_FLOAT_OES, GL_INVALID_VALUE),
        (GL_RGBA32F, GL_RGBA, GL_HALF_FLOAT_OES, GL_INVALID_VALUE),
        (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, GL_INVALID_ENUM),
        (GL_R16F, GL_RED, GL_HALF_FLOAT, GL_INVALID_ENUM),
        (GL_RGBA32F, GL_RGBA, GL_FLOAT, GL_INVALID_ENUM),
    ] {
        // SAFETY: null pixels only allocate.
        unsafe { glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 2, 2, 0, format, type_, core::ptr::null()) };
        assert_eq!(gl.error(), want, "0x{internal:x} type 0x{type_:x}");
    }
    /* and the ones an advertised extension does cover are taken */
    for (internal, format) in [(GL_RGBA8, GL_RGBA), (GL_RGB565, GL_RGB), (GL_R8, GL_RED), (GL_RG8, GL_RG)] {
        // SAFETY: as above.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 2, 2, 0, format, GL_UNSIGNED_BYTE, core::ptr::null())
        };
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{internal:x}");
    }
}

#[test]
fn tex_image_2d_unknown_internalformat_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    new_tex();
    // SAFETY: plain GL call, null image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, 0, 1, 1, 0, GL_RGB, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
}

/// `teximage2d_format_mismatch`: an unsized internal format must name the
/// same base format as `format`.
#[test]
fn tex_image_2d_unsized_internalformat_must_match_the_format() {
    let gl = TestGl::new(8, 8);
    new_tex();
    // SAFETY: plain GL call, null image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB as GLint, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);

    /* the sized ES 3.0 formats carry their own pairing and are not
     * compared this way */
    // SAFETY: plain GL call, null image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// `teximage2d_inequal_width_height_cube`: a cube map face is square.
#[test]
fn tex_image_2d_cube_face_must_be_square() {
    let gl = TestGl::new(8, 8);
    bind_new(GL_TEXTURE_CUBE_MAP);
    for f in 0..6u32 {
        // SAFETY: plain GL call, null image.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGB as GLint,
                1,
                2,
                0,
                GL_RGB,
                GL_UNSIGNED_BYTE,
                core::ptr::null(),
            )
        };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "face {f}");
    }
}

/// `teximage2d_max_width_height_*`: above GL_MAX_TEXTURE_SIZE is
/// GL_INVALID_VALUE, and the limit is the one glGetIntegerv reports.
#[test]
fn tex_image_2d_beyond_max_texture_size_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    new_tex();
    let mut max: GLint = 0;
    // SAFETY: room for one value.
    unsafe { crate::gl::state::glGetIntegerv(GL_MAX_TEXTURE_SIZE, &mut max) };
    assert_eq!(max, MAX_TEXTURE_SIZE, "the limit the shape check uses is the one GL reports");
    tex_image(0, max + 1, 1, GL_RGB, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_image(0, 1, max + 1, GL_RGB, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
}

/// `copyteximage2d_*_cube_*`: the copy calls take a cube map face. They
/// used to reject every face on GL_INVALID_ENUM, which hid the error each
/// case was really asking about.
#[test]
fn copy_tex_image_2d_takes_a_cube_face_and_checks_its_shape() {
    let gl = TestGl::new(8, 8);
    fill_surface(&gl, 8, 8);
    bind_new(GL_TEXTURE_CUBE_MAP);
    for f in 0..6u32 {
        let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
        // SAFETY: plain GL calls.
        unsafe {
            /* a well-formed face copy is accepted */
            glCopyTexImage2D(face, 0, GL_RGBA, 0, 0, 4, 4, 0);
            assert_eq!(gl.error(), GL_NO_ERROR, "face {f}");
            /* a non-square face is GL_INVALID_VALUE, not GL_INVALID_ENUM */
            glCopyTexImage2D(face, 0, GL_RGBA, 0, 0, 4, 2, 0);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "face {f}");
            /* a border is GL_INVALID_VALUE */
            glCopyTexImage2D(face, 0, GL_RGBA, 0, 0, 4, 4, 1);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "face {f}");
        }
    }
}

/// A cube face copied from the framebuffer lands in that face's rows of
/// the stacked image, not over face 0 (the faces are stacked
/// vertically).
#[test]
fn copy_tex_image_2d_writes_the_face_it_was_given() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    for f in 0..6u32 {
        // SAFETY: plain GL call.
        unsafe { glCopyTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, GL_RGBA, 0, 0, 4, 4, 0) };
        assert_eq!(gl.error(), GL_NO_ERROR, "face {f}");
    }
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.layers, t.width, t.height), (6, 4, 4));
    let s = storage(&gl, cube);
    /* every face's first row was written (the surface fill is non-zero) */
    for f in 0..6usize {
        let row = &s[f * 4 * 4 * 4..][..16];
        assert!(row.iter().any(|&b| b != 0), "face {f} was not written");
    }
}

/// `copytexsubimage2d_incomplete_framebuffer`: reading from an incomplete
/// framebuffer outranks whatever texture is bound.
#[test]
fn copy_tex_sub_image_2d_checks_the_framebuffer_first() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; an FBO with no attachment is incomplete.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glBindTexture(GL_TEXTURE_2D, name);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
    }
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
}

/// `compressedteximage2d_*_cube_*` / `_neg_level_*`: the shape of the call
/// is checked before "this core does not build that", so a bad level or
/// size is reported as GL says. A well-formed cube or mip-level call is
/// GL_INVALID_OPERATION, because only one 2D level is laid out.
#[test]
fn a_zero_sized_compressed_level_is_legal_and_allocates_nothing() {
    /* dEQP negative_api.texture.generatemipmap_zero_level_array_compressed
     * opens with exactly this call and expects GL_NO_ERROR: a 0x0 level
     * with imageSize 0 and no data is well formed, it simply has no
     * texels. The block grid is then 0 x 0 blocks and the storage is zero
     * bytes, which is not an allocation failure -- it is nothing to
     * allocate. (The PowerVR twiddled grid rounds 0 up to a 1 x 1 block,
     * so it allocated one block and never noticed; the GC7000 keeps
     * blocks in raster rows, computed 0, and asked the OSAL for a
     * zero-byte buffer.) */
    let gl = TestGl::new(8, 8);
    /* the raster-row block layout is the one that computes 0 blocks; the
     * twiddled grid rounds up to 1 and hides it */
    gl.backend_like_gc7000();
    bind_new(GL_TEXTURE_2D);
    // SAFETY: imageSize 0 with a null pointer is what the size says.
    unsafe { glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_ETC1_RGB8_OES, 0, 0, 0, 0, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR, "a 0x0 compressed level is well formed");
}

#[test]
fn compressed_tex_image_2d_reports_the_shape_on_every_face() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let blocks = [0u8; 8];
    for f in 0..6u32 {
        let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
        // SAFETY: `blocks` holds the one 4x4 ETC1 block imageSize names.
        unsafe {
            glCompressedTexImage2D(face, -1, GL_ETC1_RGB8_OES, 4, 4, 0, 8, ptr(&blocks));
            assert_eq!(gl.error(), GL_INVALID_VALUE, "negative level, face {f}");
            glCompressedTexImage2D(face, 0, GL_ETC1_RGB8_OES, 4, 4, 1, 8, ptr(&blocks));
            assert_eq!(gl.error(), GL_INVALID_VALUE, "border, face {f}");
            glCompressedTexImage2D(face, 0, GL_ETC1_RGB8_OES, -4, 4, 0, 8, ptr(&blocks));
            assert_eq!(gl.error(), GL_INVALID_VALUE, "negative width, face {f}");
            /* well formed: the face is stored (GL_INVALID_OPERATION until
             * 2026-09-24, when a compressed texture had one 2D level) */
            glCompressedTexImage2D(face, 0, GL_ETC1_RGB8_OES, 4, 4, 0, 8, ptr(&blocks));
            assert_eq!(gl.error(), GL_NO_ERROR, "cube face, face {f}");
        }
    }
    assert_eq!(gl.ctx().objs().textures[cube as usize].faces_set, 0x3f);
}

fn compressed_level(target: GLenum, level: GLint, format: GLenum, side: GLsizei, data: &[u8]) {
    // SAFETY: `data` holds imageSize bytes.
    unsafe { glCompressedTexImage2D(target, level, format, side, side, 0, data.len() as GLsizei, ptr(data)) };
}

/// dEQP-GLES2 texture.filtering.2d.*_etc1 and format.etc1_2d_pot upload
/// an ETC1 chain one glCompressedTexImage2D per level; every level above
/// 0 was GL_INVALID_OPERATION until 2026-09-24. On the GC7000 each level
/// is its own block rows, on the 64-byte boundary the descriptor's
/// LOD addresses name (vivante/texture.rs build_descriptor).
#[test]
fn an_etc1_mip_chain_is_accepted_level_by_level_and_is_complete() {
    let gl = TestGl::new(8, 8);
    gl.backend_like_gc7000();
    let name = new_tex();
    /* 16x16: 4x4 blocks, 2x2, then one block each for 4x4, 2x2, 1x1 */
    let sizes = [(16, 16usize), (8, 4), (4, 1), (2, 1), (1, 1)];
    for (l, &(side, n)) in sizes.iter().enumerate() {
        compressed_level(GL_TEXTURE_2D, l as GLint, GL_ETC1_RGB8_OES, side, &etc1(n, l as u8 + 1));
        assert_eq!(gl.error(), GL_NO_ERROR, "level {l}");
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let complete = draw::texture_bind_2d(t).incomplete == 0;
        assert_eq!(complete, l == 4, "the default mipmap filter wants the whole chain (level {l})");
    }
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.chain_levels, t.levels, t.levels_written), (5, 5, 5));
    assert_eq!((t.level_defined, t.level_bad), (0x1f, 0));
    assert_eq!(t.level_off[..5], [0, 128, 192, 256, 320]);
    assert_eq!(t.mem.size, 328);
    let s = storage(&gl, name);
    for (l, &(_, n)) in sizes.iter().enumerate() {
        let o = t.level_off[l] as usize;
        assert_eq!(s[o..o + n * 8], etc1(n, l as u8 + 1)[..], "level {l}");
    }
    let (_, _, mip_filter, mip_levels) = draw::sampling_fields(t);
    assert_eq!((mip_filter, mip_levels), (2, 5));
}

/// The twiddled layout keeps the chain too: level 1 of an 8x8 texture
/// (one block) right after level 0's 2x2 grid.
#[test]
fn a_twiddled_etc1_level_lands_after_level_0() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    compressed_level(GL_TEXTURE_2D, 0, GL_ETC1_RGB8_OES, 8, &etc1(4, 1));
    compressed_level(GL_TEXTURE_2D, 1, GL_ETC1_RGB8_OES, 4, &etc1(1, 2));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.level_off[1], t.levels), (32, 2));
    assert_eq!(storage(&gl, name)[32..40], [2u8; 8]);
}

/// A level that does not fit the chain is recorded, as glTexImage2D
/// records one (ES 2.0 3.7.10): no error, no storage, incomplete while it
/// stands; the right image clears it.
#[test]
fn an_etc1_level_that_does_not_fit_is_recorded_not_refused() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    compressed_level(GL_TEXTURE_2D, 0, GL_ETC1_RGB8_OES, 16, &etc1(16, 1));
    let bad = |gl: &TestGl| gl.ctx().objs_ref().textures[name as usize].level_bad;
    compressed_level(GL_TEXTURE_2D, 1, GL_ETC1_RGB8_OES, 4, &etc1(1, 2));
    assert_eq!((gl.error(), bad(&gl)), (GL_NO_ERROR, 0b10), "the wrong size");
    compressed_level(GL_TEXTURE_2D, 1, GL_COMPRESSED_RGBA8_ETC2_EAC, 8, &etc1(8, 2));
    assert_eq!((gl.error(), bad(&gl)), (GL_NO_ERROR, 0b10), "another format");
    compressed_level(GL_TEXTURE_2D, 1, GL_ETC1_RGB8_OES, 8, &etc1(4, 2));
    assert_eq!((gl.error(), bad(&gl)), (GL_NO_ERROR, 0));
    /* an uncompressed level over the block chain is another format too */
    tex_image(2, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    assert_eq!((gl.error(), bad(&gl)), (GL_NO_ERROR, 0b100));
    /* a 1x1 past the chain is ignored */
    compressed_level(GL_TEXTURE_2D, 5, GL_ETC1_RGB8_OES, 1, &etc1(1, 3));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((gl.error(), t.level_defined & 0x20), (GL_NO_ERROR, 0));
}

/// dEQP-GLES2 texture.format.etc1_cube_* and filtering.cube.*_etc1: six
/// faces, each with its chain. A level holds its six faces back to back
/// (level-major, the layout the GC7000 descriptor walks).
#[test]
fn etc1_cube_faces_and_levels_are_stored_level_by_level() {
    let gl = TestGl::new(8, 8);
    gl.backend_like_gc7000();
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    /* 8x8 faces: 2x2 blocks, then one block for each of 4x4, 2x2, 1x1 */
    for l in 0..4u32 {
        let (side, n) = if l == 0 { (8, 4) } else { (8 >> l, 1) };
        for f in 0..6u32 {
            let v = (l * 6 + f + 1) as u8;
            compressed_level(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, l as GLint, GL_ETC1_RGB8_OES, side, &etc1(n, v));
            assert_eq!(gl.error(), GL_NO_ERROR, "level {l} face {f}");
        }
    }
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.faces_set, t.layers, t.levels, t.level_defined, t.level_bad), (0x3f, 6, 4, 0xf, 0));
    /* level 0 is 6 x 32 bytes; each later level 6 x 8, on 64 bytes */
    assert_eq!(t.level_off[..4], [0, 192, 256, 320]);
    assert_eq!(draw::texture_bind_2d(t).incomplete, 0);
    let s = storage(&gl, cube);
    for l in 0..4u32 {
        let face = if l == 0 { 32 } else { 8 };
        for f in 0..6u32 {
            let o = t.level_off[l as usize] as usize + f as usize * face;
            assert_eq!(s[o..o + face], std::vec![(l * 6 + f + 1) as u8; face][..], "level {l} face {f}");
        }
    }
    /* a sub-image reaches the face and level it names */
    // SAFETY: one 8-byte block.
    unsafe {
        glCompressedTexSubImage2D(
            GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
            1,
            0,
            0,
            4,
            4,
            GL_ETC1_RGB8_OES,
            8,
            ptr(&[0x99u8; 8]),
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let o = 192 + 5 * 8;
    assert_eq!(storage(&gl, cube)[o..o + 8], [0x99u8; 8]);
    assert_eq!(storage(&gl, cube)[o - 8..o], [11u8; 8], "face 4 of level 1 untouched");
}

/// glCompressedTexSubImage2D into a level: its own size bounds the
/// rectangle, and a level with no image is GL_INVALID_OPERATION.
#[test]
fn compressed_sub_image_takes_a_level_at_its_own_size() {
    let gl = TestGl::new(8, 8);
    gl.backend_like_gc7000();
    let name = new_tex();
    compressed_level(GL_TEXTURE_2D, 0, GL_ETC1_RGB8_OES, 16, &etc1(16, 1));
    let b = [0x99u8; 32];
    // SAFETY: `b` holds up to four blocks; the failing calls read nothing.
    unsafe {
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 4, 4, GL_ETC1_RGB8_OES, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "level 1 has no image yet");
        compressed_level(GL_TEXTURE_2D, 1, GL_ETC1_RGB8_OES, 8, &etc1(4, 2));
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 1, 4, 4, 4, 4, GL_ETC1_RGB8_OES, 8, ptr(&b));
        assert_eq!(gl.error(), GL_NO_ERROR);
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 1, 8, 0, 4, 4, GL_ETC1_RGB8_OES, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past level 1's 8 texels");
    }
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let o = t.level_off[1] as usize;
    /* block (1,1) of a 2-block-wide level is its fourth */
    assert_eq!(storage(&gl, name)[o..o + 32], [[2u8; 24].as_slice(), &[0x99; 8]].concat());
}
