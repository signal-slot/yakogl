// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ETC1 decoded at upload (YakoglBackend::etc1_decoded_at_upload).

use super::*;

/// Two ETC1 blocks with known texels (src/gl/etc1.rs's hand vectors):
/// A is (144, 76, 8) in its left two columns and (217, 255, 255) in its
/// right two; B is a differential, flipped block.
const ETC1_A: [u8; 8] = [0x82, 0x4c, 0x0f, 0x1c, 0x00, 0x00, 0xff, 0xff];
const ETC1_B: [u8; 8] = [0x83, 0xfc, 0x01, 0x57, 0xa5, 0xc3, 0x3c, 0x96];

fn etc1_image(target: GLenum, level: GLint, w: GLsizei, h: GLsizei, data: &[u8]) {
    // SAFETY: `data` holds imageSize bytes.
    unsafe { glCompressedTexImage2D(target, level, GL_ETC1_RGB8_OES, w, h, 0, data.len() as GLsizei, ptr(data)) };
}

/// Texel (x, y) of face `face` of level `level` of texture `name`, as stored.
fn stored_texel(gl: &TestGl, name: GLuint, level: u32, face: u32, x: u32, y: u32) -> [u8; 4] {
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let (lw, lh) = level_size(t, level);
    let o = t.level_off[level as usize] as usize + (((face * lh + y) * t.level_pitch(lw) + x) * 4) as usize;
    let s = storage(gl, name);
    [s[o], s[o + 1], s[o + 2], s[o + 3]]
}

/// Every texel of a w x h level (face `face`) against the decode of its
/// block in `blocks` (rows of ceil(w/4) blocks).
fn assert_decoded(gl: &TestGl, name: GLuint, level: u32, face: u32, w: u32, h: u32, blocks: &[[u8; 8]]) {
    let bw = w.div_ceil(4);
    for y in 0..h {
        for x in 0..w {
            let want = crate::gl::etc1::decode_block(&blocks[((y / 4) * bw + x / 4) as usize]);
            assert_eq!(
                stored_texel(gl, name, level, face, x, y),
                want[((y % 4) * 4 + x % 4) as usize],
                "level {level} face {face} texel ({x}, {y})"
            );
        }
    }
}

#[test]
fn etc1_is_decoded_into_an_rgb_level_when_the_backend_asks() {
    let gl = TestGl::new(4, 4);
    gl.backend_decodes_etc1();
    let name = new_tex();
    etc1_image(GL_TEXTURE_2D, 0, 8, 4, &[ETC1_A, ETC1_B].concat());
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.texfmt, t.block_bytes), (8, 4, GLES_TEXFMT_RGBA8, 0));
    assert_eq!((t.format, t.type_), (GL_RGB, GL_UNSIGNED_BYTE), "an RGB texture like glTexImage2D's");
    assert_eq!(stored_texel(&gl, name, 0, 0, 0, 0), [144, 76, 8, 255]);
    assert_eq!(stored_texel(&gl, name, 0, 0, 3, 3), [217, 255, 255, 255]);
    assert_decoded(&gl, name, 0, 0, 8, 4, &[ETC1_A, ETC1_B]);
}

#[test]
fn etc1_decoded_npot_image_cuts_its_edge_blocks() {
    /* the path of the three mip-less cases (format.etc1_2d_npot and
     * wrap.clamp_clamp_*_npot_etc1: one 113x89 level): a size that is a
     * multiple of 4 on neither axis, here 13x9 = 4x3 blocks */
    let gl = TestGl::new(4, 4);
    gl.backend_decodes_etc1();
    let name = new_tex();
    let grid: Vec<[u8; 8]> = (0..12).map(|i| if i % 3 == 0 { ETC1_B } else { ETC1_A }).collect();
    etc1_image(GL_TEXTURE_2D, 0, 13, 9, &grid.concat());
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.levels), (13, 9, 1));
    assert_decoded(&gl, name, 0, 0, 13, 9, &grid);
    /* nothing is written past the image: the pair-padded 14th column
     * keeps the cleared storage */
    assert_eq!(t.level_pitch(13), 14);
    for y in 0..9 {
        assert_eq!(stored_texel(&gl, name, 0, 0, 13, y), [0; 4], "padding texel of row {y}");
    }
}

#[test]
fn etc1_decoded_mip_levels_and_cube_faces_are_taken() {
    let gl = TestGl::new(4, 4);
    gl.backend_decodes_etc1();
    /* a full chain, 8x8 down to 1x1, as filtering.2d.*_etc1 uploads it */
    let name = new_tex();
    etc1_image(GL_TEXTURE_2D, 0, 8, 8, &[ETC1_A, ETC1_B, ETC1_B, ETC1_A].concat());
    for (level, size) in [(1, 4), (2, 2), (3, 1)] {
        etc1_image(GL_TEXTURE_2D, level, size, size, &ETC1_B);
        assert_eq!(gl.error(), GL_NO_ERROR, "level {level}");
    }
    assert_eq!(gl.ctx().objs_ref().textures[name as usize].levels, 4);
    assert_decoded(&gl, name, 0, 0, 8, 8, &[ETC1_A, ETC1_B, ETC1_B, ETC1_A]);
    for (level, size) in [(1, 4), (2, 2), (3, 1)] {
        assert_decoded(&gl, name, level, 0, size, size, &[ETC1_B]);
    }
    /* a cube map, one call per face (filtering.cube.*_etc1) */
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    for f in 0..6 {
        let block = if f % 2 == 0 { ETC1_A } else { ETC1_B };
        etc1_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, 4, 4, &block);
        assert_eq!(gl.error(), GL_NO_ERROR, "face {f}");
    }
    for f in 0..6 {
        let block = if f % 2 == 0 { ETC1_A } else { ETC1_B };
        assert_decoded(&gl, cube, 0, f, 4, 4, &[block]);
    }
}

#[test]
fn etc1_decode_keeps_the_upload_errors() {
    let gl = TestGl::new(4, 4);
    gl.backend_decodes_etc1();
    let name = new_tex();
    etc1_image(GL_TEXTURE_2D, 0, 8, 4, &ETC1_A);
    assert_eq!(gl.error(), GL_INVALID_VALUE, "imageSize of an 8x4 image is two blocks");
    etc1_image(GL_TEXTURE_2D, 0, 8, 8, &[ETC1_A; 4].concat());
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* level 1 of an 8x8 chain is 4x4: a 2x2 one is recorded, holds no
     * texels and leaves the texture incomplete, as glTexImage2D takes it
     * (ES 2.0 3.7.10); its texels must not land in the chain's level 1 */
    etc1_image(GL_TEXTURE_2D, 1, 2, 2, &ETC1_B);
    assert_eq!(gl.error(), GL_NO_ERROR);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(stored_texel(&gl, name, 1, 0, x, y), [0; 4], "chain level 1 texel ({x}, {y})");
        }
    }
    /* OES_compressed_ETC1_RGB8_texture: no CompressedTexSubImage2D */
    // SAFETY: `ETC1_A` holds one block.
    unsafe { glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_ETC1_RGB8_OES, 8, ptr(&ETC1_A)) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_decoded(&gl, name, 0, 0, 8, 8, &[ETC1_A; 4]);
}

#[test]
fn etc1_stays_compressed_on_a_backend_that_samples_it() {
    /* the PowerVR-shaped mock (etc1_decoded_at_upload false): the path
     * this change leaves as it was -- blocks stored as ETC2 RGB, levels
     * and cube faces included, never decoded */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    etc1_image(GL_TEXTURE_2D, 0, 4, 4, &ETC1_A);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.texfmt, t.block_bytes), (GLES_TEXFMT_ETC2_RGB, 8));
    assert_eq!(storage(&gl, name)[..8], ETC1_A, "the block itself, not texels");
    etc1_image(GL_TEXTURE_2D, 1, 2, 2, &ETC1_B);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.texfmt, t.block_bytes), (GLES_TEXFMT_ETC2_RGB, 8), "level 1 kept as blocks");
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    etc1_image(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 0, 4, 4, &ETC1_A);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.texfmt, t.block_bytes), (GLES_TEXFMT_ETC2_RGB, 8), "a cube face kept as blocks");
}

#[test]
fn compressed_etc2_rgb_blocks_are_stored_twiddled() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.texfmt, t.block_bytes), (8, 8, GLES_TEXFMT_ETC2_RGB, 8));
    assert_eq!((t.block_w, t.block_h, t.chain_levels, t.levels), (2, 2, 4, 1));
    assert_eq!((t.format, t.type_), (GL_COMPRESSED_RGB8_ETC2, 0));
    /* level 0's 2x2 blocks, then one block for each of 4x4, 2x2 and 1x1 */
    assert_eq!(t.mem.size, 32 + 3 * 8);
    /* twiddled order: (0,0) (0,1) (1,0) (1,1) = source blocks 1, 3, 2, 4 */
    let s = level0_blocks(&gl, name);
    assert_eq!(s, [[1u8; 8], [3; 8], [2; 8], [4; 8]].concat());
}

#[test]
fn compressed_etc2_rgba_uses_16_byte_blocks() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGBA8_ETC2_EAC, 8, 4, &blocks(2, 16));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.texfmt, t.block_bytes, t.block_w, t.block_h), (GLES_TEXFMT_ETC2_RGBA, 16, 2, 1));
    assert_eq!(level0_blocks(&gl, name), [[1u8; 16], [2; 16]].concat());
}

/// The compressed sRGB ETC2 formats are stored as blocks in their own
/// texel classes where the back end samples them (the PowerVR, the
/// GC7000UL and the V3D, in an ES 3.0 report), and stay GL_INVALID_ENUM, with nothing
/// stored, everywhere else. The RGB one has no alpha, as
/// GL_COMPRESSED_RGB8_ETC2.
#[test]
fn compressed_srgb_etc2_is_stored_as_blocks_in_the_srgb_class() {
    let gl = TestGl::new(4, 4);
    let stored = (cfg!(feature = "gpu-powervr") || cfg!(feature = "gpu-vivante") || cfg!(feature = "gpu-v3d"))
        && !crate::REPORT_ES2;
    for (format, bb, class, no_alpha) in [
        (GL_COMPRESSED_SRGB8_ETC2, 8usize, GLES_TEXFMT_ETC2_SRGB_RGB, true),
        (GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC, 16, GLES_TEXFMT_ETC2_SRGB_RGBA, false),
    ] {
        let name = new_tex();
        compressed_image(format, 8, 4, &blocks(2, bb));
        let t = &gl.ctx().objs_ref().textures[name as usize];
        if !stored {
            assert_eq!(gl.error(), GL_INVALID_ENUM, "format {format:#x}");
            assert_eq!((t.block_bytes, t.mem.impl_.is_null()), (0, true), "format {format:#x}: nothing stored");
            continue;
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "format {format:#x}");
        assert_eq!((t.texfmt, t.block_bytes, t.format), (class, bb as u8, format));
        assert_eq!(draw::texture_has_no_alpha(t), no_alpha, "format {format:#x}");
        assert_eq!(level0_blocks(&gl, name), blocks(2, bb));
        /* a sub-image of the same format replaces a block */
        let b = [9u8; 16];
        // SAFETY: one block of `bb` bytes.
        unsafe { glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 4, 0, 4, 4, format, bb as GLsizei, ptr(&b[..bb])) };
        assert_eq!(gl.error(), GL_NO_ERROR, "format {format:#x}: sub-image");
        assert_eq!(level0_blocks(&gl, name)[bb..], b[..bb], "format {format:#x}: the second block");
    }
}

#[test]
fn compressed_etc1_is_stored_as_etc2_rgb() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_ETC1_RGB8_OES, 4, 4, &blocks(1, 8));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_ETC2_RGB);
    assert_eq!(level0_blocks(&gl, name), [1u8; 8]);
}

#[test]
fn compressed_npot_size_gets_a_power_of_two_block_grid() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* 10x5 texels = 3x2 blocks, held in a 4x2 grid */
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 10, 5, &blocks(6, 8));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.block_w, t.block_h), (10, 5, 4, 2));
    /* then 5x2 (2 blocks, a 2x1 grid), 2x1 and 1x1 */
    assert_eq!(t.mem.size, 8 * 8 + 2 * 8 + 8 + 8);
    let s = level0_blocks(&gl, name);
    /* index = y | x0 << 1 | (x >> 1) << 2: source block (bx,by) = by * 3 + bx + 1 */
    /* slots 6 and 7 are never written: the cleared storage */
    let want_blocks: [u8; 8] = [1, 4, 2, 5, 3, 6, 0, 0];
    for (i, b) in want_blocks.iter().enumerate() {
        assert_eq!(s[i * 8..i * 8 + 8], [*b; 8], "grid slot {i}");
    }
}

/// The twiddled chain's level offsets are the TPU's: Mesa
/// pvr_image_plane_setup_mip_levels lays level l out as
/// max(1, (POT(W)/4) >> l) x max(1, (POT(H)/4) >> l) blocks, packed.
/// Written here from that formula, independently of `level_block_grid`,
/// for a NPOT size where a level's own size rounds differently (17x5:
/// level 1 is 8 texels, 2 blocks, where the TPU steps 4), a wide POT
/// and a square POT one.
#[test]
fn the_twiddled_etc_chain_is_laid_out_as_the_tpu_walks_it() {
    let _gl = TestGl::new(4, 4);
    let mesa = |w: u32, h: u32, levels: u32| -> (Vec<u32>, u32) {
        let (bw0, bh0) = (w.next_power_of_two().div_ceil(4), h.next_power_of_two().div_ceil(4));
        let (mut off, mut at) = (Vec::new(), 0u32);
        for l in 0..levels {
            off.push(at);
            at += (bw0 >> l).max(1) * (bh0 >> l).max(1) * 8;
        }
        (off, at)
    };
    for (w, h) in [(17u32, 5u32), (64, 16), (16, 16)] {
        let (off, levels, bytes) = compressed_chain_layout(w, h, 1, 8).expect("fits");
        let (want, want_bytes) = mesa(w, h, levels as u32);
        assert_eq!(&off[..levels as usize], &want[..], "{w}x{h}: level offsets");
        assert_eq!(bytes, want_bytes, "{w}x{h}: chain bytes");
    }
}

#[test]
fn a_backend_that_reads_block_rows_gets_rows_and_no_padded_grid() {
    /* upstream d8279b8: Mesa gives a compressed resource
     * ETNA_LAYOUT_LINEAR and pads it by nothing, so the GC7000 reads 4x4
     * blocks as plain raster rows; only the twiddled order needs a
     * power-of-two grid, because it interleaves the coordinates' bits. */
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = new_tex();
    /* 10x5 texels = 3x2 blocks, and 3x2 is what the storage holds */
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 10, 5, &blocks(6, 8));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.block_w, t.block_h), (3, 2), "no power-of-two padding");
    /* level 0 48 bytes; 5x2 (2x1 blocks), 2x1 and 1x1 each start on
     * this backend's 64-byte level boundary */
    assert_eq!(t.level_off[..4], [0, 64, 128, 192]);
    assert_eq!(t.mem.size, 192 + 8);
    let s = level0_blocks(&gl, name);
    /* block (bx, by) at by * 3 + bx, which is the order they arrived in */
    for i in 0..6 {
        assert_eq!(s[i * 8..i * 8 + 8], [(i + 1) as u8; 8], "block {i}");
    }
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_3d_texture_is_stacked_for_a_backend_that_walks_the_stack() {
    /* upstream b0e3e4a: the GC7000's texture unit looks for slice k at
     * k * SLICE, which a grid is not; stacked is what a 2D array already
     * does here, and its layer stride is the same pitch * height. */
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let name = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL call; no texels are read.
    unsafe {
        glTexImage3D(GL_TEXTURE_3D, 0, GL_RGBA8 as GLint, 2, 2, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null())
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.layers), (2, 2, 4));
    assert_eq!(t.grid_cols, 0, "no grid: the slices are stacked");
    /* the 3D chain: 2x2x4, 1x1x2, 1x1x1 -- the depth outlasts the sides,
     * so the last level is past the 2D chain of 2x2 (tex3d-finish) */
    assert_eq!(t.chain_levels, 3, "2x2x4 gets room for its whole 3D chain");
    /* level 0 is four stacked 2x2 slices, and each level after it starts
     * on the 64-byte boundary this backend fetches levels from, with
     * four slots of the level's size (the GC7000's walk) */
    /* pitch 2 x (2 rows, then 1, then 1) x 4 slices x 4 bytes */
    let (level0, level1, level2): (u32, u32, u32) = (2 * 2 * 4 * 4, 2 * 4 * 4, 2 * 4 * 4);
    assert_eq!(t.level_off[1], level0);
    assert_eq!(t.level_off[2], (level0 + level1).next_multiple_of(64));
    assert_eq!(t.mem.size as u32, 128 + level2);
}

#[test]
fn compressed_null_data_allocates_only() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: null data.
    unsafe {
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 8, 8, 0, 32, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().textures[name as usize].mem.size, 32 + 3 * 8, "room for the chain");
}

#[test]
fn compressed_image_errors() {
    let gl = TestGl::new(4, 4);
    let data = blocks(4, 8);
    // SAFETY: `data` holds 32 bytes; the failing calls read nothing.
    unsafe {
        /* nothing bound is the default texture object (ES 3.0 3.8), and
         * a compressed image lands in it like any other */
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 8, 8, 0, 32, ptr(&data));
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.ctx().objs().textures[MAX_TEXTURES].block_bytes != 0);
        let name = new_tex();
        glCompressedTexImage2D(GL_TEXTURE_CUBE_MAP, 0, GL_COMPRESSED_RGB8_ETC2, 8, 8, 0, 32, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 8, 8, 0, 32, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not a compressed format");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 8, 8, 0, 31, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "imageSize");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGBA8_ETC2_EAC, 8, 8, 0, 32, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "imageSize of the RGBA format is 64");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, -8, 8, 0, 32, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 8, 8, 1, 32, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "border");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 4100, 4, 0, 1025 * 8, ptr(&data));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "beyond the maximum texture size");
        assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
    }
}

#[test]
fn compressed_image_out_of_memory() {
    let gl = TestGl::new(4, 4);
    new_tex();
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn compressed_respecify_same_size_reuses_the_storage() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    gl.mem_events();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &[9u8; 32]);
    assert_eq!(gl.mem_events(), []);
    assert_eq!(level0_blocks(&gl, name), [9u8; 32]);
}

#[test]
fn compressed_respecify_under_a_pending_kick_reallocates() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    let old = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.ctx().objs().textures[name as usize].last_use = 3;
    gl.set_kick_pending(3, true);
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &[9u8; 32]);
    assert_ne!(gl.ctx().objs().textures[name as usize].mem.gpu, old);
}

#[test]
fn compressed_sub_image_replaces_whole_blocks() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    let b = [0x99u8; 8];
    // SAFETY: one 8-byte block.
    unsafe { glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 4, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* block (1,0) is grid slot 2 */
    assert_eq!(level0_blocks(&gl, name), [[1u8; 8], [3; 8], [0x99; 8], [4; 8]].concat());
}

#[test]
fn compressed_sub_image_partial_block_at_the_texture_edge() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 6, 6, &blocks(4, 8));
    let b = [0x99u8; 8];
    // SAFETY: one 8-byte block.
    unsafe {
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 4, 4, 2, 2, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* a partial block that does not reach the edge is refused */
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert_eq!(level0_blocks(&gl, name), [[1u8; 8], [3; 8], [2; 8], [0x99; 8]].concat());
}

#[test]
fn compressed_sub_image_errors() {
    let gl = TestGl::new(4, 4);
    let b = [0x99u8; 16];
    // SAFETY: the failing calls read nothing.
    unsafe {
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "no texture");
        let name = new_tex();
        compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
        glCompressedTexSubImage2D(GL_TEXTURE_CUBE_MAP, 0, 0, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_RGB, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_COMPRESSED_RGBA8_ETC2_EAC, 16, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "format differs from the texture's");
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "level");
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 2, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "offset inside a block");
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 8, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "outside");
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, -4, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 16, ptr(&b));
        assert_eq!(gl.error(), GL_INVALID_VALUE, "imageSize");
        assert_eq!(level0_blocks(&gl, name), [[1u8; 8], [3; 8], [2; 8], [4; 8]].concat(), "untouched");
    }
}

#[test]
fn uncompressed_updates_of_a_compressed_texture_are_invalid_operation() {
    let gl = TestGl::new(4, 4);
    new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    // SAFETY: plain GL calls.
    unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn compressed_sub_image_on_an_uncompressed_texture_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let b = [0u8; 8];
    // SAFETY: the failing call reads nothing.
    unsafe { glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&b)) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}
