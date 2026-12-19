// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 entry points that are not available.

use super::*;

#[test]
fn tex_3d_entry_points_reject_2d_targets() {
    let gl = TestGl::new(4, 4);
    // SAFETY: no pixels are read.
    unsafe {
        glTexImage3D(GL_TEXTURE_2D, 0, 0, 1, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexSubImage3D(GL_TEXTURE_2D, 0, 0, 0, 0, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexStorage3D(GL_TEXTURE_2D, 1, GL_RGBA8, 1, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        /* a 2D target is GL_INVALID_ENUM (ES 3.0 3.8.6; this pinned
         * GL_INVALID_OPERATION until 2026-09-24) */
        glCompressedTexImage3D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, 4, 4, 1, 0, 8, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    assert_eq!(gl.live_allocs(), 1);
}

/// glCompressedTexImage3D on GL_TEXTURE_2D_ARRAY stores its layers as a
/// cube map's faces are, back to back within each level, and
/// glCompressedTexSubImage3D reaches a run of layers (dEQP-GLES3
/// negative_api.texture.compressedtexsubimage3d*, which could not set
/// up their texture until 2026-09-24). imageSize is checked for every
/// ES 3.0 format, stored or not (compressedteximage2d_invalid_size).
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_compressed_2d_array_holds_its_layers_level_by_level() {
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000();
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    let etc2 = GL_COMPRESSED_RGBA8_ETC2_EAC;
    /* three 8x8 layers of 2x2 blocks, block i of layer l = l * 4 + i + 1 */
    let data: Vec<u8> = (0..12u8).flat_map(|b| [b + 1; 16]).collect();
    // SAFETY: `data` holds the 3 x 4 blocks imageSize names.
    unsafe { glCompressedTexImage3D(GL_TEXTURE_2D_ARRAY, 0, etc2, 8, 8, 3, 0, 192, ptr(&data)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[arr as usize];
    assert_eq!((t.layers, t.block_bytes, t.chain_levels), (3, 16, 4));
    assert_eq!(storage(&gl, arr)[..192], data[..]);
    /* layer 2's block (1,1) replaced */
    // SAFETY: one 16-byte block.
    unsafe { glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 4, 4, 2, 4, 4, 1, etc2, 16, ptr(&[0x99u8; 16])) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, arr)[2 * 64 + 48..2 * 64 + 64], [0x99u8; 16]);
    // SAFETY: the failing calls read nothing.
    unsafe {
        glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 2, 4, 4, 2, etc2, 32, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "layers 2 and 3 of three");
        glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 0, 8, 8, 1, etc2, 63, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "imageSize");
        glCompressedTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 1, 0, 0, 4, 4, 1, etc2, 16, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "an offset inside a block");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_SIGNED_R11_EAC, 16, 16, 0, 256, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "an EAC R11 16x16 image is 128 bytes");
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_SIGNED_R11_EAC, 16, 16, 0, 128, core::ptr::null());
        /* decoded at upload where the back end samples R16F, else not stored */
        let stored = stored_decoded_format(GL_COMPRESSED_SIGNED_R11_EAC).is_some();
        assert_eq!(
            gl.error(),
            if stored { GL_NO_ERROR } else { GL_INVALID_ENUM },
            "right size, a format {}",
            if stored { "decoded at upload" } else { "not stored" }
        );
    }
}
