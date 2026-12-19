// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 3D textures: slices tiled in a grid (upstream c1e6084).

use super::*;

#[cfg(not(feature = "report-es2"))]
fn binding_3d() -> GLint {
    let mut v: GLint = -1;
    // SAFETY: room for one value.
    unsafe { crate::gl::state::glGetIntegerv(GL_TEXTURE_BINDING_3D, &mut v) };
    v
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn a_3d_texture_has_its_own_binding() {
    let gl = TestGl::new(4, 4);
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    let vol = bind_new(GL_TEXTURE_3D);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let c = gl.ctx();
    assert_eq!((c.bound_texture_2d_array[0], c.bound_texture_3d[0]), (arr, vol));
    assert_eq!((c.objs().textures[vol as usize].target, c.objs().textures[vol as usize].layers), (GL_TEXTURE_3D, 1));
    assert_eq!(binding_3d(), vol as GLint);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D_ARRAY, vol);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a 3D texture is not an array");
        glActiveTexture(GL_TEXTURE3);
        assert_eq!(binding_3d(), 0, "per unit");
        glActiveTexture(GL_TEXTURE0);
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDeleteTextures(1, &vol);
    }
    assert!(!gl.ctx().objs().textures[vol as usize].used);
    assert_eq!((binding_3d(), gl.ctx().bound_texture_2d_array[0]), (0, arr));
}

#[test]
fn grid_columns_are_the_ceiling_of_the_square_root() {
    let got: Vec<u32> = [0, 1, 2, 4, 5, 9, 10, 16, 17, 256, 1024].iter().map(|&d| grid_cols_for(d)).collect();
    assert_eq!(got, [1, 1, 2, 2, 3, 3, 4, 4, 5, 16, 32]);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_storage_3d_lays_out_the_grid_then_each_levels_grid() {
    let gl = TestGl::new(4, 4);
    let vol = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL call.
    /* 3 levels: 5 -> 2 -> 1 (4 is more than the chain, GL_INVALID_OPERATION) */
    unsafe { glTexStorage3D(GL_TEXTURE_3D, 3, GL_RGBA16F, 3, 2, 5) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[vol as usize];
    /* 5 slices: 3 columns, 2 rows of 3x2 -> a 9x4 level 0, the one level
     * the backend is told of; then level 1 (1x1x2) and level 2 (1x1x1),
     * each a grid of the same 3 columns, one row: 3 texels at pitch 4
     * (tex3d-finish) */
    assert_eq!((t.width, t.height, t.layers, t.grid_cols), (3, 2, 5, 3));
    assert_eq!((t.levels, t.chain_levels, t.texfmt), (1, 1, GLES_TEXFMT_RGBA16F));
    assert_eq!((t.format, t.type_), (GL_RGBA, GL_HALF_FLOAT));
    let level0 = tex_pitch(9) as usize * 4 * 8;
    let level = tex_pitch(3) as usize * 8;
    assert_eq!(t.level_off[..3], [0, level0 as u32, (level0 + level) as u32]);
    assert_eq!(t.mem.size, level0 + 2 * level);
    /* a power-of-two grid: no chain the backend is told of either (a
     * fresh texture: the storage above is immutable); levels 1 (4x2 grid
     * of two 2x2 slices) and 2 (1x1x1, a 2-texel pitch) after level 0 */
    let vol = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_3D, 3, GL_RGBA8, 4, 4, 4) };
    let t = &gl.ctx().objs_ref().textures[vol as usize];
    assert_eq!((t.grid_cols, t.chain_levels, t.levels), (2, 1, 1));
    assert_eq!(t.mem.size, 8 * 8 * 4 + 4 * 2 * 4 + 2 * 4);
    /* storage of a 2D array afterwards is laid out as stacked layers again */
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 4, 4, 4) };
    assert_eq!(gl.ctx().objs().textures[arr as usize].grid_cols, 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// The ES 3.0 *_INTEGER formats are known enums: an upload in a pairing
/// this GL does not unpack is GL_INVALID_OPERATION, not GL_INVALID_ENUM
/// (dEQP-GLES3 negative_api.texture.teximage2d, texsubimage2d/3d), and
/// glGetInternalformativ knows the integer renderable formats, with no
/// sample counts (state_query.internal_format.*_samples).
#[test]
fn integer_formats_are_known_enums() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    let null = core::ptr::null();
    let mut n: GLint = -1;
    // SAFETY: no texels are read; `n` is one GLint.
    unsafe {
        /* ES 2.0 has no such enum: GL_INVALID_ENUM there, as before */
        let want = if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION };
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA32UI as GLint, 1, 1, 0, GL_RGBA_INTEGER, GL_INT, null);
        assert_eq!(gl.error(), want);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGBA_INTEGER, GL_UNSIGNED_INT, null);
        assert_eq!(gl.error(), want);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, 0x1234, GL_UNSIGNED_BYTE, null);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "still an enum error for a name that is no format");
        crate::gl::framebuffer::glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8UI, GL_NUM_SAMPLE_COUNTS, 1, &mut n);
        assert_eq!((gl.error(), n), (GL_NO_ERROR, 0));
    }
}

/// ES 3.0 3.8.4: more levels than floor(log2(max side)) + 1 is
/// GL_INVALID_OPERATION; a 3D chain counts the depth, an array's does not
/// (dEQP-GLES3 negative_api.texture.texstorage{2d,3d}_invalid_levels).
/// A 3D texture's level past log2(GL_MAX_3D_TEXTURE_SIZE) is
/// GL_INVALID_VALUE in glTexSubImage3D before the storage is looked for
/// (texsubimage3d_max_level). All three passed or answered
/// GL_INVALID_OPERATION until 2026-09-24.
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_storage_level_counts_and_the_3d_level_cap() {
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_2D);
    // SAFETY: plain GL calls; no texels are read.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 6, GL_RGBA8, 16, 4);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "16x4 has 5 levels");
        glTexStorage2D(GL_TEXTURE_2D, 5, GL_RGBA8, 16, 4);
        assert_eq!(gl.error(), GL_NO_ERROR);
        bind_new(GL_TEXTURE_3D);
        glTexStorage3D(GL_TEXTURE_3D, 5, GL_RGBA8, 8, 2, 2);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "8x2x2 has 4 levels");
        bind_new(GL_TEXTURE_2D_ARRAY);
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 2, GL_RGBA8, 2, 2, 16);
        assert_eq!(gl.error(), GL_NO_ERROR, "an array's layers are no level");
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 3, GL_RGBA8, 2, 2, 16);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glTexSubImage3D(GL_TEXTURE_3D, 9, 0, 0, 0, 0, 0, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "level 9 of a 3D texture");
    }
}

/// ES 3.0's texture parameters read back what was set, with table
/// 6.10's initial values (dEQP-GLES3 state_query.texture.*, 80 cases
/// that read an error until 2026-09-24): the LODs as floats through the
/// float calls and rounded through the integer ones, a negative base or
/// max level GL_INVALID_VALUE, a swizzle outside RGBA01 GL_INVALID_ENUM.
#[test]
fn es3_texture_parameters_read_back_what_was_set() {
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_2D);
    let geti = |p| {
        let mut v: GLint = -7;
        // SAFETY: one GLint.
        unsafe { glGetTexParameteriv(GL_TEXTURE_2D, p, &mut v) };
        v
    };
    let getf = |p| {
        let mut v: GLfloat = -7.0;
        // SAFETY: one GLfloat.
        unsafe { glGetTexParameterfv(GL_TEXTURE_2D, p, &mut v) };
        v
    };
    if crate::REPORT_ES2 {
        assert_eq!(geti(GL_TEXTURE_SWIZZLE_R), -7, "not an ES 2.0 parameter");
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        return;
    }
    assert_eq!(
        [GL_TEXTURE_SWIZZLE_R, GL_TEXTURE_SWIZZLE_A, GL_TEXTURE_WRAP_R, GL_TEXTURE_COMPARE_FUNC].map(geti),
        [GL_RED as GLint, GL_ALPHA as GLint, GL_REPEAT as GLint, GL_LEQUAL as GLint]
    );
    assert_eq!((geti(GL_TEXTURE_BASE_LEVEL), geti(GL_TEXTURE_MAX_LEVEL)), (0, 1000));
    assert_eq!((getf(GL_TEXTURE_MIN_LOD), getf(GL_TEXTURE_MAX_LOD)), (-1000.0, 1000.0));
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SWIZZLE_G, GL_ONE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 44524);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 44524);
        glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MIN_LOD, -74.5457);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SWIZZLE_B, GL_RGBA as GLint);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    assert_eq!(geti(GL_TEXTURE_SWIZZLE_G), GL_ONE as GLint);
    assert_eq!((geti(GL_TEXTURE_BASE_LEVEL), geti(GL_TEXTURE_MAX_LEVEL)), (44524, 44524));
    assert_eq!((getf(GL_TEXTURE_MIN_LOD), geti(GL_TEXTURE_MIN_LOD)), (-74.5457, -75));
    assert_eq!(geti(GL_TEXTURE_COMPARE_MODE), GL_COMPARE_REF_TO_TEXTURE as GLint);
    assert_eq!(gl.ctx().objs_ref().textures[gl.ctx().bound_texture_2d[0] as usize].max_level, MAX_LEVEL_DEFAULT);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_storage_3d_limits() {
    let gl = TestGl::new(4, 4);
    let vol = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL calls; nothing is uploaded.
    unsafe {
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 1, 1, 1025);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "at most 1024 slices");
        /* 4 slices: 2 columns; 8193 * 2 texels exceed the TPU's 16384 */
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 8193, 1, 4);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 1, 8193, 3);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        assert!(gl.ctx().objs().textures[vol as usize].mem.impl_.is_null(), "nothing allocated");
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 1, 1, 1024);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    let t = &gl.ctx().objs_ref().textures[vol as usize];
    /* level 0's 32x32 grid, then levels 1..8 (MAX_3D_LEVELS): 512 down to
     * 4 slices of 1x1 in 32 columns, 16, 8, 4, 2 rows and then one */
    let rows = [32u32, 16, 8, 4, 2, 1, 1, 1, 1];
    assert_eq!((t.grid_cols, t.layers), (32, 1024));
    assert_eq!(t.mem.size, rows.iter().map(|r| 32 * *r as usize * 4).sum::<usize>());
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_image_3d_writes_each_slice_into_its_tile() {
    let gl = TestGl::new(4, 4);
    let vol = bind_new(GL_TEXTURE_3D);
    let mut px = Vec::new();
    for z in 0..5u8 {
        px.extend([0x10 + z, 0x20 + z, 0x30 + z, 0x40 + z, 0x50 + z, 0x60 + z, 0x70 + z, 0x80 + z]);
    }
    // SAFETY: `px` holds 5 slices of one 2x1 row.
    unsafe { glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA8 as GLint, 2, 1, 5, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[vol as usize];
    assert_eq!((t.width, t.height, t.layers, t.grid_cols, t.levels), (2, 1, 5, 3, 1));
    /* a 6x2 grid: slices 0..2 on row 0, 3..4 on row 1, the last tile
     * untouched; then the grids of levels 1 (1x1x2) and 2 (1x1x1), one
     * row of 3 columns at pitch 4 each */
    let st = storage(&gl, vol);
    assert_eq!(st.len(), 6 * 2 * 4 + 2 * 4 * 4);
    assert_eq!(st[..24], px[..24]);
    assert_eq!(st[24..40], px[24..40]);
    assert_eq!(st[40..48], [0; 8], "the cleared storage");
    /* one texel of slice 4, column 1: x = 1 + 1 * 2 */
    let one = [1u8, 2, 3, 4];
    // SAFETY: `one` holds one texel.
    unsafe { glTexSubImage3D(GL_TEXTURE_3D, 0, 1, 0, 4, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&one)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, vol)[(6 + 3) * 4..(6 + 4) * 4], one);
    /* a level above 0 of another size than the chain's (level 1 is
     * 1x1x2) is no error, and recorded as not fitting */
    // SAFETY: as above.
    unsafe { glTexImage3D(GL_TEXTURE_3D, 1, GL_RGBA8 as GLint, 1, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&one)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_ne!(gl.ctx().objs().textures[vol as usize].level_bad & 2, 0);
    /* level 1 of the chain's size is held in its own grid after level 0,
     * and the backend is still told of level 0 alone */
    let two = [9u8, 8, 7, 6, 5, 4, 3, 2];
    // SAFETY: `two` holds two 1x1 slices.
    unsafe { glTexImage3D(GL_TEXTURE_3D, 1, GL_RGBA8 as GLint, 1, 1, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&two)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, vol)[48..56], two);
    let t = &gl.ctx().objs_ref().textures[vol as usize];
    assert_eq!((t.levels, t.level_off[1], t.level_bad & 2), (1, 48, 0));
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_sub_image_3d_checks_the_slice_size_not_the_grid() {
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_3D);
    let two = solid(2, 9);
    // SAFETY: plain GL calls; `two` holds two texels.
    unsafe {
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 2, 2, 3);
        glTexSubImage3D(GL_TEXTURE_3D, 0, 1, 0, 0, 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&two));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past the slice's width, though inside the grid");
        glTexSubImage3D(GL_TEXTURE_3D, 0, 0, 0, 2, 2, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&two));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past the last slice");
        glTexSubImage3D(GL_TEXTURE_3D, 1, 0, 0, 0, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&two));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "one level only");
        glTexSubImage3D(GL_TEXTURE_3D, 0, 0, 1, 2, 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&two));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_image_3d_stacks_the_layers_of_an_array() {
    let gl = TestGl::new(4, 4);
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    let mut px = Vec::new();
    for z in 0..3u8 {
        px.extend(solid(2, 0x30 + z));
    }
    // SAFETY: `px` holds 3 slices of one 2x1 row (4-byte texels: no padding).
    unsafe { glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, GL_RGBA8 as GLint, 2, 1, 3, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[arr as usize];
    assert_eq!((t.width, t.height, t.layers), (2, 1, 3));
    assert_eq!(storage(&gl, arr)[..24], px[..]);
    /* one layer replaced */
    let one = solid(2, 0x77);
    // SAFETY: `one` holds one 2x1 slice.
    unsafe { glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 2, 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&one)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, arr)[16..24], one[..]);
    // SAFETY: plain GL calls (nothing is read on the error paths).
    unsafe {
        glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 2, 2, 1, 2, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&one));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past the last layer");
        glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 0, 1, 1, 1, 0x1234, GL_UNSIGNED_BYTE, ptr(&one));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            GL_RGBA8 as GLint,
            2,
            1,
            1025,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        assert_eq!(gl.error(), GL_INVALID_VALUE, "at most 1024 layers");
        glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            1,
            GL_RGBA8 as GLint,
            1,
            1,
            2,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        assert_eq!(gl.error(), GL_INVALID_VALUE, "a level must keep the layer count");
        /* nothing bound to TEXTURE_3D is that target's default texture
         * object (ES 3.0 3.8), which takes the image */
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA8 as GLint, 1, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().objs().textures[MAX_TEXTURES + 3].width, 1);
    }
    /* "glTexImage3D(3D): not available on OpenGL ES 2.0" is not asserted:
     * no code logs that line (this build takes TEXTURE_3D, as above), so
     * a check on it could never fail. */
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_storage_3d_lays_out_the_array_chain() {
    let gl = TestGl::new(4, 4);
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL calls.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 2, GL_R16F, 4, 4, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[arr as usize];
    assert_eq!(
        (t.layers, t.texfmt, t.bpp, t.levels, t.format, t.type_),
        (2, GLES_TEXFMT_R16F, 2, 2, GL_RED, GL_HALF_FLOAT)
    );
    /* level 0 is 4 x (4 * 2) of 2-byte texels */
    assert_eq!(t.level_off[1], 4 * 8 * 2);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_R16F, 4, 4, 0);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        /* upstream 6a1c6df: a depth texture is a sized format now, so
         * this one is refused for being immutable already, not for its
         * internal format */
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_DEPTH_COMPONENT16, 4, 4, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        /* Nothing bound to TEXTURE_3D is that target's default object,
         * which ES 3.0 3.8.4 refuses immutable storage (this pinned it
         * accepted until 2026-09-24; see `tex_storage_errors`). */
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        assert!(!gl.ctx().objs().textures[MAX_TEXTURES + 3].immutable);
    }
}

#[test]
/* The sized float internal formats are ES 3.0's; the report-es2
 * surface refuses them at glTexImage2D, so this asks about a
 * capability that build does not offer. */
#[cfg(not(feature = "report-es2"))]
fn float_internal_formats_store_float_texels() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let texel = [1.0f32, 0.5, -2.0, 0.25];
    // SAFETY: one RGBA float texel.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F as GLint, 1, 1, 0, GL_RGBA, GL_FLOAT, ptr(&texel)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_RGBA16F);
    let halves: Vec<u8> = [0x3C00u16, 0x3800, 0xC000, 0x3400].iter().flat_map(|h| h.to_ne_bytes()).collect();
    assert_eq!(storage(&gl, name)[..8], halves[..]);

    /* R32F keeps the red float; R16F its half; bytes normalise to [0, 1] */
    // SAFETY: one RGBA float texel.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_R32F as GLint, 1, 1, 0, GL_RGBA, GL_FLOAT, ptr(&texel)) };
    assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_R32F);
    assert_eq!(storage(&gl, name)[..4], 1.0f32.to_ne_bytes());
    // SAFETY: plain GL calls; one LUMINANCE_ALPHA byte texel.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_R16F as GLint,
            1,
            1,
            0,
            GL_LUMINANCE_ALPHA,
            GL_UNSIGNED_BYTE,
            ptr(&[255u8, 0]),
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..2], 0x3C00u16.to_ne_bytes());
}

/// Two float texels of `comps` components each, none of them a half:
/// out of the half range, below its precision, and odd low bits.
#[cfg(not(feature = "report-es2"))]
fn wide_floats(comps: usize) -> Vec<f32> {
    let all = [1.0e30f32, -7.0e-9, f32::from_bits(0x3f80_0001), -0.0, 65_520.0, 1.0 / 3.0, -2.5e-6, 3.0e38];
    (0..2).flat_map(|t| all[t * 4..t * 4 + comps].to_vec()).collect()
}

/// `wide_floats` as the 128-bit class holds them.
#[cfg(not(feature = "report-es2"))]
fn wide_stored(comps: usize) -> Vec<u8> {
    f32_bytes(&widened(&wide_floats(comps), comps))
}

#[test]
/* The sized float internal formats are ES 3.0's (see above). */
#[cfg(not(feature = "report-es2"))]
fn rgba32f_names_store_the_128_bit_class_where_the_gc_samples_it() {
    let gl = TestGl::new(4, 4);
    /* the GC build as it is (its mask holds the class); any other build
     * through the hooks */
    let _own = (!cfg!(any(feature = "gpu-vivante", feature = "gpu-powervr", feature = "gpu-v3d")))
        .then(|| OwnClass::set(true, true));
    for (ifmt, format, comps) in [(GL_RGBA32F, GL_RGBA, 4), (GL_RGB32F, GL_RGB, 3), (GL_RG32F, GL_RG, 2)] {
        /* glTexImage2D: the floats as given, 16 bytes a texel */
        let name = new_tex();
        let src = wide_floats(comps);
        // SAFETY: two float texels of `format`.
        unsafe { glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 2, 1, 0, format, GL_FLOAT, ptr(&src)) };
        assert_eq!(gl.error(), GL_NO_ERROR, "{ifmt:#x}");
        let t = &gl.ctx().objs().textures[name as usize];
        assert_eq!((t.texfmt, t.bpp, t.rgba32f), (GLES_TEXFMT_RGBA32F, 16, ifmt == GL_RGBA32F), "{ifmt:#x}");
        assert_eq!(storage(&gl, name)[..32], wide_stored(comps)[..], "{ifmt:#x}");

        /* glTexSubImage2D of the second texel; table 3.2 pairs the
         * names with GL_FLOAT alone */
        let one = [-1.5f32, 2.0e20, 7.0, -8.0];
        // SAFETY: one float texel of `format`.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 0, 1, 1, format, GL_FLOAT, ptr(&one)) };
        assert_eq!(gl.error(), GL_NO_ERROR, "{ifmt:#x}");
        let want = widened(&one[..comps], comps);
        assert_eq!(storage(&gl, name)[16..32], f32_bytes(&want)[..], "{ifmt:#x}");
        let halves = [0u16; 4];
        // SAFETY: one half texel of `format`.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 0, 1, 1, format, GL_HALF_FLOAT, ptr(&halves)) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{ifmt:#x}: a half-float sub-image");

        /* not filterable (ES 3.0 3.8.14): no generated chain */
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{ifmt:#x}: glGenerateMipmap");

        /* glTexStorage2D, then the texels through an unpack buffer */
        let name = new_tex();
        // SAFETY: plain GL call.
        unsafe { glTexStorage2D(GL_TEXTURE_2D, 2, ifmt, 2, 1) };
        assert_eq!(gl.error(), GL_NO_ERROR, "{ifmt:#x}");
        let t = &gl.ctx().objs().textures[name as usize];
        assert_eq!((t.texfmt, t.bpp, t.rgba32f), (GLES_TEXFMT_RGBA32F, 16, ifmt == GL_RGBA32F), "{ifmt:#x}");
        let src = f32_bytes(&wide_floats(comps));
        let mut buf: GLuint = 0;
        // SAFETY: plain GL calls; `src` is valid for its length.
        unsafe {
            glGenBuffers(1, &mut buf);
            glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buf);
            glBufferData(GL_PIXEL_UNPACK_BUFFER, src.len() as GLsizeiptr, ptr(&src), GL_STATIC_DRAW);
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 1, format, GL_FLOAT, core::ptr::null());
            glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "{ifmt:#x}: unpack buffer");
        assert_eq!(storage(&gl, name)[..32], wide_stored(comps)[..], "{ifmt:#x}: unpack buffer");
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{ifmt:#x}: glGenerateMipmap");
    }
}

#[test]
/* The sized float internal formats are ES 3.0's (see above). */
#[cfg(not(feature = "report-es2"))]
fn rgba32f_names_store_halves_without_the_128_bit_class() {
    let gl = TestGl::new(4, 4);
    /* each through the converter its path had before: the original
     * tables' for GL_RGBA32F, es3_formats' for the other two (they
     * round the out-of-range and tiny values apart) */
    let halves = |ifmt: GLenum, comps: usize| -> Vec<u8> {
        let half = if ifmt == GL_RGBA32F { float_to_half } else { es3_formats::f32_to_half };
        widened(&wide_floats(comps), comps).into_iter().flat_map(|f| half(f).to_ne_bytes()).collect()
    };
    /* this build as it is, on a back end that does not opt in (the
     * Mali): GL_RGBA32F is halves; then the GC's choice with the class
     * out of the mask, where the three names are halves alike */
    let cases: &[(bool, Option<bool>)] =
        if cfg!(any(feature = "gpu-vivante", feature = "gpu-powervr", feature = "gpu-v3d")) {
            &[(true, Some(false))]
        } else {
            &[(false, None), (true, Some(false))]
        };
    for &(own, sampled) in cases {
        let _own = sampled.map(|s| OwnClass::set(own, s));
        let names: &[(GLenum, GLenum, usize)] = if sampled.is_some() {
            &[(GL_RGBA32F, GL_RGBA, 4), (GL_RGB32F, GL_RGB, 3), (GL_RG32F, GL_RG, 2)]
        } else {
            &[(GL_RGBA32F, GL_RGBA, 4)]
        };
        for &(ifmt, format, comps) in names {
            let name = new_tex();
            let src = wide_floats(comps);
            // SAFETY: two float texels of `format`.
            unsafe { glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 2, 1, 0, format, GL_FLOAT, ptr(&src)) };
            assert_eq!(gl.error(), GL_NO_ERROR, "{ifmt:#x}");
            let t = &gl.ctx().objs().textures[name as usize];
            assert_eq!((t.texfmt, t.bpp, t.rgba32f), (GLES_TEXFMT_RGBA16F, 8, ifmt == GL_RGBA32F), "{ifmt:#x}");
            assert_eq!(t.es3_fmt, es3_formats::find(ifmt).map_or(0, |(i, _)| i), "{ifmt:#x}");
            assert_eq!(storage(&gl, name)[..16], halves(ifmt, comps)[..], "{ifmt:#x}");
            // SAFETY: plain GL call.
            unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, ifmt, 2, 1) };
            let t = &gl.ctx().objs().textures[name as usize];
            assert_eq!((t.texfmt, t.bpp), (GLES_TEXFMT_RGBA16F, 8), "{ifmt:#x}: glTexStorage2D");
        }
    }
}

#[test]
/* The sized float internal formats are ES 3.0's; the report-es2
 * surface refuses them at glTexImage2D, so this asks about a
 * capability that build does not offer. */
#[cfg(not(feature = "report-es2"))]
fn half_float_upload_treats_subnormals_as_zero() {
    /* the upload's decoder drops subnormal halves (far below 1/255) */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let texel = [0x0001u16, 0x3C00, 0x0000, 0x3C00];
    // SAFETY: one RGBA half texel.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F as GLint, 1, 1, 0, GL_RGBA, GL_HALF_FLOAT, ptr(&texel)) };
    let want: Vec<u8> = [0x0000u16, 0x3C00, 0x0000, 0x3C00].iter().flat_map(|h| h.to_ne_bytes()).collect();
    assert_eq!(storage(&gl, name)[..8], want[..]);
}

#[test]
/* The sized float internal formats are ES 3.0's; the report-es2
 * surface refuses them at glTexImage2D, so this asks about a
 * capability that build does not offer. */
#[cfg(not(feature = "report-es2"))]
fn switching_the_texel_format_reallocates() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let first = gl.ctx().objs().textures[name as usize].mem.gpu;
    // SAFETY: plain GL call.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F as GLint, 2, 2, 0, GL_RGBA, GL_FLOAT, core::ptr::null()) };
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_ne!(t.mem.gpu, first);
    assert_eq!((t.texfmt, t.bpp), (GLES_TEXFMT_RGBA16F, 8));
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn out_of_memory_storage_logs_the_layout() {
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_2D_ARRAY);
    gl.logs();
    gl.fail_alloc_in(1);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA16F, 3, 2, 4) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    /* NPOT: one level of 4 x 8 texels of 8 bytes */
    assert_eq!(
        gl.logs(),
        ["texture 3x2 x4 fmt 5 (1 levels, 256 bytes): out of GPU memory", "GL error 0x505 in glTexStorage3D"]
    );
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn generate_mipmap_fills_the_chain_of_a_cube_map_and_of_a_float_array() {
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL calls.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 2, 2) };
    for f in 0..6u32 {
        let px = solid(4, 20 * f as u8);
        // SAFETY: the 2x2 face image.
        unsafe {
            glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
        };
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!(t.levels, t.chain_levels);
    /* level 1 is 1 x 6: one texel per face, one texel a row (the TPU
     * reads a 1-wide level at its own width) */
    let off = t.level_off[1] as usize;
    let s = storage(&gl, cube);
    for f in 0..6usize {
        assert_eq!(s[off + f * 4], 20 * f as u8, "face {f}");
    }

    /* upstream 2c48538: float texels get a chain too (Quick 3D generates
     * the mip chain of its HDR environment textures) */
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA16F, 2, 2, 2);
        glGenerateMipmap(GL_TEXTURE_2D_ARRAY);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[arr as usize];
    assert_eq!(t.levels, t.chain_levels);
    assert!(t.chain_levels > 1);
}

#[test]
fn the_mip_chain_of_a_cube_map_is_one_faces() {
    /* upstream 6ced57d: a cube map keeps its six faces stacked in one
     * linear texture, and halving that whole height each level gave a
     * 512x512 cube twelve levels instead of ten. The two tails (3 rows,
     * then 1) cannot hold six faces at all, and the backend was told to
     * sample levels that do not exist. */
    assert_eq!(chain_layout(512, 512, 6, 4, false, 0, true).unwrap().1, 10);
    assert_eq!(chain_layout(512, 512, 1, 4, false, 0, true).unwrap().1, 10, "and a 2D texture is unchanged");
    /* level i is `layers` faces of (w >> i) x (h >> i), and the step to
     * the next level is the rounded stacked height (24 -> 32 rows) halved
     * per level, see the next test */
    let (off, levels, bytes, pitch) = chain_layout(4, 4, 6, 4, false, 0, true).unwrap();
    assert_eq!((levels, pitch), (3, 0), "the packed layout has no chain pitch");
    assert_eq!(&off[..3], [0, 4 * 32 * 4, 4 * 32 * 4 + 2 * 16 * 4]);
    /* the 1x1 tail: eight rows (six faces) of one texel, one texel a row */
    assert_eq!(bytes, off[2] + 8 * 4);
}

#[test]
fn a_backend_that_walks_the_layers_gets_the_chain_packed() {
    /* pot_stack false (native_layered_textures, the V3D): every level is
     * its six faces packed, no rounded height -- a 512 RGBA8 cube is six
     * times the 2D 512 chain, 8,388,600 bytes, not 11,184,800 */
    let (off, levels, bytes, pitch) = chain_layout(512, 512, 6, 4, false, 0, false).unwrap();
    let (_, _, bytes_2d, _) = chain_layout(512, 512, 1, 4, false, 0, false).unwrap();
    assert_eq!((levels, pitch), (10, 0));
    assert_eq!(bytes, 6 * bytes_2d);
    assert_eq!(bytes, 8_388_600);
    let (mut lw, mut o) = (512u32, 0u32);
    for (i, &got) in off.iter().enumerate().take(levels as usize) {
        assert_eq!(got, o, "level {i}");
        o += tex_pitch(lw) * lw * 6 * 4;
        lw = (lw / 2).max(1);
    }
    /* the 1x1 tail: six faces, six one-texel rows */
    assert_eq!(bytes, off[9] + 6 * 4);
    /* the rule the PowerVR keeps: the same cube, rounded */
    assert_eq!(chain_layout(512, 512, 6, 4, false, 0, true).unwrap().2, 11_184_800);
    /* one level, and 2D textures, are the same either way */
    assert_eq!(chain_layout(512, 512, 6, 4, true, 0, false), chain_layout(512, 512, 6, 4, true, 0, true));
    assert_eq!(chain_layout(64, 32, 1, 4, false, 0, false), chain_layout(64, 32, 1, 4, false, 0, true));
}

#[test]
fn a_stacked_chain_steps_by_the_power_of_two_rounded_height() {
    /* The PowerVR TPU finds level i+1 from level 0's address with Mesa's
     * pvr_image_plane_setup_mip_levels arithmetic: the level-0 extent
     * rounded up to a power of two whenever there is more than one level.
     * A 512 RGBA16F cube is 512 x 3072 stacked, rounded to 4096, so the
     * TPU reads level 1 at 512*4096*8; the packed 512*3072*8 made Qt
     * Quick 3D's prefiltered light probe black above level 0 (the C-era
     * fix, board-measured 2026-09-22: mean abs error 88.6 -> 3.4 /255). */
    let (off, levels, bytes, _) = chain_layout(512, 512, 6, 8, false, 0, true).unwrap();
    assert_eq!(levels, 10);
    assert_eq!(off[1], 512 * 4096 * 8);
    /* level i: (512 >> i) wide, 4096 >> i rows, every step */
    for i in 1..levels as usize {
        let step = tex_pitch(512 >> (i - 1)) * (4096 >> (i - 1)) * 8;
        assert_eq!(off[i] - off[i - 1], step, "level {i}");
    }
    /* the last level holds six faces of one texel in eight one-texel rows */
    assert_eq!(bytes, off[9] + 8 * 8);

    /* a height that is already a power of two is laid out as before:
     * 2D textures, and arrays of 1, 2 or 4 layers */
    for &(w, h, layers) in &[(8u32, 4u32, 1u32), (4096, 1, 1), (512, 512, 1), (16, 16, 2), (16, 16, 4)] {
        let (off, levels, _, _) = chain_layout(w, h, layers, 4, false, 0, true).unwrap();
        let (mut lw, mut lh, mut o) = (w, h, 0u32);
        for (i, &got) in off.iter().enumerate().take(levels as usize) {
            assert_eq!(got, o, "{w}x{h} x{layers} level {i}");
            o += tex_pitch(lw) * lh * layers * 4;
            lw = (lw / 2).max(1);
            lh = (lh / 2).max(1);
        }
    }

    /* one level, or an NPOT texture (which has one), is not padded */
    assert_eq!(chain_layout(512, 512, 6, 8, true, 0, true).unwrap().2, 512 * 3072 * 8);
    assert_eq!(chain_layout(6, 6, 6, 4, false, 0, true).unwrap().2, 6 * 36 * 4);

    /* an array wider than tall keeps every layer's row once its height is
     * one: the storage never holds fewer rows than a level writes */
    let (off, levels, bytes, _) = chain_layout(8, 1, 3, 4, false, 0, true).unwrap();
    assert_eq!(levels, 4);
    for i in 1..levels as usize {
        assert!(off[i] - off[i - 1] >= tex_pitch(8 >> (i - 1)) * 3 * 4, "level {i}");
    }
    assert!(bytes - off[3] >= 3 * 4, "three one-texel rows");

    /* the GC7000's one-stride layout is untouched by the rounding */
    let (off, _, _, pitch) = chain_layout(4, 4, 6, 4, false, 64, false).unwrap();
    assert_eq!((pitch, off[1]), (4, 4 * 4 * 6 * 4));
}

#[test]
fn a_one_wide_level_above_a_wider_base_is_one_texel_a_row() {
    /* dEQP's non-square mipmap texture is 32x64: its chain ends 1x2,
     * 1x1. The TPU is told level 0's stride only and reads level L at its
     * own width (Mesa pvr_image_plane_setup_mip_levels: pitch = cpp *
     * width); pair-padded rows put the 1x2 level's second row in the
     * padding, and a cube's 1x6 tail read black and neighbouring faces
     * on the board (texture.mipmap.cube.basic images, 2026-09-23). */
    let (off, levels, bytes, _) = chain_layout(32, 64, 1, 4, false, 0, true).unwrap();
    assert_eq!(levels, 7);
    /* 32x64, 16x32, 8x16, 4x8, 2x4 at their widths, then 1x2 and 1x1 */
    let before_1x2: u32 = [(32, 64), (16, 32), (8, 16), (4, 8), (2, 4)].iter().map(|&(w, h)| w * h * 4).sum();
    assert_eq!(off[5], before_1x2);
    assert_eq!(off[6], off[5] + 2 * 4, "1x2: two one-texel rows");
    assert_eq!(bytes, off[6] + 4);
    assert_eq!(one_wide_level_pitch(32, 1, true), 1);
    /* the base of a 1-wide texture keeps its pair pitch (the descriptor
     * states it), and so does a texture with no chain */
    assert_eq!(one_wide_level_pitch(1, 1, true), 2);
    assert_eq!(one_wide_level_pitch(32, 1, false), 2);
    assert_eq!(one_wide_level_pitch(32, 2, true), 2);

    /* an upload into the 1x2 level writes its rows one texel apart */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let px: Vec<u8> = [0x11u8, 0x22].iter().flat_map(|v| [*v; 4]).collect();
    // SAFETY: the 1x2 image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 1, GL_RGBA as GLint, 1, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(t.level_pitch(1), 1);
    let o = t.level_off[1] as usize;
    assert_eq!(&storage(&gl, name)[o..o + 8], &[0x11, 0x11, 0x11, 0x11, 0x22, 0x22, 0x22, 0x22]);
}

#[test]
fn a_backend_that_wants_one_stride_gets_a_chain_laid_out_that_way() {
    /* upstream 8ffe61c and 85dd12f: the GC7000's descriptor names all
     * sixteen level addresses but carries one LINEAR_STRIDE for the whole
     * chain, and fetches a level from a 64-byte boundary. With the packed
     * layout it read level 1's second row at level 0's stride and landed
     * in level 2. */
    let (off, levels, bytes, pitch) = chain_layout(4, 4, 1, 4, false, 64, false).unwrap();
    assert_eq!((levels, pitch), (3, 4), "every level at level 0's pitch");
    /* 4x4 at 16 bytes a row is 64; level 1 is two rows of that pitch (32
     * bytes) rounded up to the next 64-byte boundary */
    assert_eq!(&off[..3], [0, 64, 128]);
    assert_eq!(bytes, 128 + 4 * 4, "the 1x1 tail is one row of the chain pitch");
    /* the packed layout is what it was */
    let (off, _, _, pitch) = chain_layout(4, 4, 1, 4, false, 0, true).unwrap();
    assert_eq!((pitch, &off[..3]), (0, &[0u32, 64, 80][..]));
}

#[test]
fn the_chain_pitch_reaches_the_levels_a_texture_writes_and_filters() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    /* level 0 red, then the chain from it */
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &solid(16, 0x11));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.chain_pitch, t.chain_levels), (4, 3));
    assert_eq!(t.level_off[1], 64, "level 1 starts on a 64-byte boundary");
    assert_eq!(t.level_off[2], 128);
    assert_eq!(t.level_pitch(2), 4, "level 1 is two texels wide but four apart");
    /* an upload into level 1 writes its rows at the chain's pitch */
    // SAFETY: the 2x2 image.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 1, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&solid(4, 0x22)))
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    assert_eq!(&s[64..72], &[0x22; 8], "row 0 of level 1");
    assert_eq!(&s[80..88], &[0x22; 8], "row 1, one chain pitch (16 bytes) later");
    assert_eq!(&s[72..80], &[0; 8], "the pad between them is untouched");
}

#[test]
fn generate_mipmap_filters_at_the_chain_pitch() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    /* level 0: the left half 0x40, the right half 0x80 */
    let mut px = Vec::new();
    for _ in 0..4 {
        px.extend(solid(2, 0x40));
        px.extend(solid(2, 0x80));
    }
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &px);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let (o1, o2) = (t.level_off[1] as usize, t.level_off[2] as usize);
    let s = storage(&gl, name);
    /* level 1: 2x2, its two rows one chain pitch apart, halves kept */
    assert_eq!(&s[o1..o1 + 8], &[0x40, 0x40, 0x40, 0x40, 0x80, 0x80, 0x80, 0x80]);
    assert_eq!(&s[o1 + 16..o1 + 24], &[0x40, 0x40, 0x40, 0x40, 0x80, 0x80, 0x80, 0x80]);
    /* level 2: one texel, the mean of the two halves */
    assert_eq!(&s[o2..o2 + 4], &[0x60; 4]);
}

#[test]
fn generate_mipmap_filters_each_cube_face_on_its_own() {
    /* upstream 6ced57d: walking the stacked image as one tall texture
     * blends two faces together once a face is one row high. Measured on
     * the board as a light probe whose faces bled into one another. */
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_CUBE_MAP, 3, GL_RGBA8, 4, 4) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    for f in 0..6u32 {
        let px = solid(16, 20 * f as u8);
        // SAFETY: the 4x4 face image.
        unsafe {
            glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, 0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
        };
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.chain_levels, t.levels), (3, 3), "4x4 faces: 4x4, 2x2, 1x1");
    let (off1, off2) = (t.level_off[1] as usize, t.level_off[2] as usize);
    let s = storage(&gl, cube);
    for f in 0..6usize {
        /* level 1: 2x2 per face, four texels of the face's own value */
        assert_eq!(s[off1 + f * 2 * 2 * 4], 20 * f as u8, "level 1, face {f}");
        /* level 2: one texel per face, one texel a row. A filter that
         * read across faces would average two of them here. */
        assert_eq!(s[off2 + f * 4], 20 * f as u8, "level 2, face {f}");
    }
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn copy_tex_sub_image_3d_writes_one_slice_of_an_array() {
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 2, 2, 3) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: plain GL call.
    unsafe { glCopyTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 1, 1, 0, 2, 2) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* slice 1 holds the copy, the slices around it are untouched */
    let s = storage(&gl, arr);
    let want: Vec<u8> = [surf_texel(1, 3), surf_texel(2, 3), surf_texel(1, 2), surf_texel(2, 2)].concat();
    assert_eq!(s[16..32], want[..]);
    assert!(s[..16].iter().all(|&b| b == 0) && s[32..48].iter().all(|&b| b == 0));
    // SAFETY: plain GL calls; nothing is read on the error paths.
    unsafe {
        glCopyTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 3, 0, 0, 2, 2);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past the last slice");
        glCopyTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 1, 0, 0, 0, 0, 2, 2);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "past the width of the level");
        glCopyTexSubImage3D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 0, 2, 2);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not an array or 3D target");
    }
    /* a 3D texture tiles its slices in a grid, not a stack: slice 1 of
     * 2x2x2 is the right half of a 4x2 grid (refused with
     * GL_INVALID_OPERATION until tex3d-finish) */
    let vol = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL calls; nothing is read.
    unsafe {
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA8 as GLint, 2, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glCopyTexSubImage3D(GL_TEXTURE_3D, 0, 0, 0, 1, 0, 0, 2, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, vol);
    assert_eq!(s[8..16], [surf_texel(0, 3), surf_texel(1, 3)].concat()[..]);
    assert_eq!(s[24..32], [surf_texel(0, 2), surf_texel(1, 2)].concat()[..]);
    assert!(s[..8].iter().chain(&s[16..24]).all(|&b| b == 0), "slice 0 untouched");
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn compressed_tex_sub_image_3d_has_no_storage_to_write_into() {
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call; nothing is read.
    unsafe {
        glCompressedTexSubImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            0,
            0,
            0,
            4,
            4,
            1,
            GL_COMPRESSED_RGB8_ETC2,
            8,
            core::ptr::null(),
        )
    };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 buffer target */
fn a_texture_upload_reads_a_bound_unpack_buffer_at_its_offset() {
    /* ES 3.0 3.7.1: with PIXEL_UNPACK_BUFFER bound the pointer argument
     * is a byte offset into that buffer. Reading it as a pointer
     * dereferenced the offset. */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut src = vec![0u8; 32];
    src[16..32].copy_from_slice(&ramp(4));
    let mut buf: GLuint = 0;
    // SAFETY: plain GL calls; `src` is valid for its length.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buf);
        glBufferData(GL_PIXEL_UNPACK_BUFFER, 32, ptr(&src), GL_STATIC_DRAW);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, 16 as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..16], ramp(4)[..]);
    // SAFETY: plain GL call; the offset is past the end of the buffer.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, 64 as *const c_void);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "an offset past the end of the buffer");
    // SAFETY: plain GL call.
    unsafe { glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0) };
}

/// An upload that would read past the end of the bound unpack buffer,
/// or from an offset that is not a multiple of the type's datum, is
/// GL_INVALID_OPERATION and reads nothing (ES 3.0 3.7.1). The buffer's
/// size bounded no read until 2026-09-24: dEQP-GLES3
/// negative_api.texture.teximage3d_invalid_buffer_target unpacked
/// 64 x 64 x 64 texels from 512 bytes and the process died.
///
/// Revert check: pass 0 for the size in `unpack_source` again and the
/// 3D upload below reads 1 MiB past a 512-byte buffer (a crash here, as
/// in dEQP); drop the datum check and the offset-3 upload succeeds.
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn an_upload_past_the_unpack_buffer_or_misaligned_is_refused() {
    let gl = TestGl::new(4, 4);
    let mut buf: GLuint = 0;
    let mut tex: GLuint = 0;
    let data = vec![0u8; 512];
    // SAFETY: plain GL calls; `data` is valid for its length.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buf);
        glBufferData(GL_PIXEL_UNPACK_BUFFER, 512, ptr(&data), GL_DYNAMIC_COPY);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_3D, tex);
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA as GLint, 64, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "1 MiB of texels from 512 bytes");
    // SAFETY: as above.
    unsafe {
        glTexImage3D(
            GL_TEXTURE_3D,
            0,
            GL_RGB5_A1 as GLint,
            4,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_SHORT_5_5_5_1,
            3 as *const c_void,
        );
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "offset 3 is not a multiple of a 16-bit datum");
    // SAFETY: as above.
    unsafe {
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA as GLint, 4, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, 256 as *const c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "exactly 256 bytes from 256: the last byte is the buffer's last");
    // SAFETY: as above.
    unsafe {
        glTexSubImage3D(GL_TEXTURE_3D, 0, 0, 0, 0, 4, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, 257 as *const c_void);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "one byte past the end");
    // SAFETY: plain GL call.
    unsafe { glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0) };
}

/// The four halves of an RGBA16F texel at byte offset `off`.
#[cfg(not(feature = "report-es2"))] /* only the ES 3.0 tests use it */
fn halves4(s: &[u8], off: usize) -> [f32; 4] {
    core::array::from_fn(|c| draw::half_to_float(u16::from_le_bytes([s[off + c * 2], s[off + c * 2 + 1]])))
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn generate_mipmap_averages_rgba16f_texels_as_floats() {
    /* upstream 2c48538: the box filter averages halves as floats */
    let gl = TestGl::new(4, 4);
    let t = bind_new(GL_TEXTURE_2D);
    let mut px = [0u8; 2 * 2 * 8];
    /* the four texels of level 0: r = 1, 2, 4, 8; g/b/a = 0 */
    for (i, r) in [1.0f32, 2.0, 4.0, 8.0].into_iter().enumerate() {
        px[i * 8..i * 8 + 2].copy_from_slice(&float_to_half(r).to_le_bytes());
    }
    // SAFETY: px holds the 2x2 RGBA16F image.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA16F, 2, 2);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_HALF_FLOAT, ptr(&px));
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let off = gl.ctx().objs().textures[t as usize].level_off[1] as usize;
    let s = storage(&gl, t);
    assert_eq!(halves4(&s, off), [3.75, 0.0, 0.0, 0.0], "(1 + 2 + 4 + 8) / 4");
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn generate_mipmap_averages_r32f_rows_at_the_padded_pitch() {
    /* a 4 x 1 R32F texture: level 1 is 2 x 1, level 2 is 1 x 1 but
     * stored 2 texels wide (GL_TEX_PITCH) */
    let gl = TestGl::new(4, 4);
    let t = bind_new(GL_TEXTURE_2D);
    let px: [u8; 16] = core::array::from_fn(|i| [1.0f32, 3.0, 10.0, 20.0][i / 4].to_le_bytes()[i % 4]);
    // SAFETY: px holds the 4x1 R32F image.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_R32F, 4, 1);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 1, GL_RED, GL_FLOAT, ptr(&px));
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let ctx = gl.ctx();
    let (o1, o2) =
        (ctx.objs().textures[t as usize].level_off[1] as usize, ctx.objs().textures[t as usize].level_off[2] as usize);
    let s = storage(&gl, t);
    let f = |o: usize| f32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
    assert_eq!([f(o1), f(o1 + 4)], [2.0, 15.0]);
    assert_eq!(f(o2), 8.5, "the 2-wide level-1 row is read at its own pitch");
}

#[test]
fn tex_parameters_and_queries_follow_the_target_binding() {
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let mut v: GLint = 0;
        glGetTexParameteriv(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, &mut v);
        assert_eq!(v, GL_CLAMP_TO_EDGE as GLint);
        glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, &mut v);
        assert_eq!(gl.error(), GL_NO_ERROR, "the 2D target's default object answers");
        assert_eq!(v, GL_REPEAT as GLint, "which still has GL's initial values");
        /* a face target names the cube map binding here too */
        glTexParameteri(GL_TEXTURE_CUBE_MAP_NEGATIVE_X, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(gl.ctx().objs().textures[cube as usize].mag_filter, GL_NEAREST);
}

#[test]
fn attach_external_is_one_layer_with_the_surface_texel_size() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 4 * 2 * 2];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 2, GLES_SURF_RGB565), 0);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.layers, t.bpp), (1, 2));
}
