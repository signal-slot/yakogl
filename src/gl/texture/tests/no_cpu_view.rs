// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! no CPU view of GPU memory.

use super::*;

#[test]
fn tex_image_without_a_cpu_view_converts_in_chunks_through_gpu_write() {
    let gl = TestGl::new(4, 4);
    gl.set_cpu_mapping(false);
    let name = new_tex();
    /* 70 texels a row: one 64-texel chunk and a 6-texel one per row; the
     * client rows are 212 bytes apart (GL_UNPACK_ALIGNMENT 4) */
    let rgb: Vec<u8> = (0..212 * 2).map(|i| (i % 251) as u8).collect();
    let texel = |x: usize, y: usize| {
        let o = y * 212 + x * 3;
        [rgb[o], rgb[o + 1], rgb[o + 2], 255]
    };
    tex_image(0, 70, 2, GL_RGB, GL_UNSIGNED_BYTE, &rgb);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let m = tex_mem(&gl, name);
    assert!(m.cpu.is_null());
    let s = storage(&gl, name);
    for y in 0..2 {
        for x in 0..70 {
            assert_eq!(s[(y * 70 + x) * 4..][..4], texel(x, y), "texel {x},{y}");
        }
    }
    assert!(gl.cache_ops().is_empty());
    /* and a sub-rectangle across the chunk boundary */
    tex_sub_image(0, 60, 1, 8, 1, GL_RGB, &ramp(6));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let want: Vec<u8> = ramp(6).chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    assert_eq!(storage(&gl, name)[(70 + 60) * 4..][..32], want[..]);
    assert_eq!(storage(&gl, name)[(70 + 59) * 4..][..4], texel(59, 1));
}

#[test]
fn tex_image_without_a_cpu_view_keeps_the_even_row_pitch() {
    let gl = TestGl::new(4, 4);
    gl.set_cpu_mapping(false);
    let name = new_tex();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(15));
    let s = storage(&gl, name);
    let src = ramp(15);
    for row in 0..3 {
        assert_eq!(s[row * 24..row * 24 + 20], src[row * 20..row * 20 + 20], "row {row}");
        assert_eq!(s[row * 24 + 20..row * 24 + 24], [0; 4], "pad texel of row {row}");
    }
}

#[test]
fn compressed_upload_without_a_cpu_view_writes_each_block() {
    let gl = TestGl::new(4, 4);
    let mapped = new_tex();
    compressed_image(GL_COMPRESSED_RGBA8_ETC2_EAC, 10, 5, &blocks(6, 16));
    gl.set_cpu_mapping(false);
    let unmapped = new_tex();
    compressed_image(GL_COMPRESSED_RGBA8_ETC2_EAC, 10, 5, &blocks(6, 16));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(tex_mem(&gl, unmapped).cpu.is_null());
    assert_eq!(storage(&gl, unmapped)[..6 * 16], storage(&gl, mapped)[..6 * 16]);
}

#[test]
fn generate_mipmap_without_a_cpu_view_keeps_the_base_level_only() {
    let gl = TestGl::new(4, 4);
    gl.set_cpu_mapping(false);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[3u8; 64]);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (1, 3));
    /* 4x4 (64 bytes), 2x2 (16), 1x1 (4) */
    assert_eq!(storage(&gl, name)[64..], [0; 20], "no level was written (the cleared storage)");
    assert!(gl.cache_ops().is_empty());
}

#[test]
fn a_failing_texture_upload_is_reported() {
    let gl = TestGl::new(4, 4);
    gl.set_cpu_mapping(false);
    new_tex();
    gl.fail_gpu_write_in(1);
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glTexImage2D");
    /* the clear failed, so there is no storage to write into yet */
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.error(), GL_NO_ERROR, "glTexImage2D again");
    gl.fail_gpu_write_in(1);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glTexSubImage2D");
    new_tex();
    gl.fail_gpu_write_in(1);
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 4, 4, &blocks(1, 8));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "glCompressedTexImage2D");
}

#[test]
fn updating_a_texture_a_pending_kick_samples_leaves_that_kick_the_old_texels() {
    let gl = TestGl::new(16, 16);
    let prog = gl.program("uv.vert", "texture.frag");
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[1u8; 16]);
    // SAFETY: plain GL calls; `tri` outlives the draw.
    unsafe {
        use crate::gl::{draw::*, program::*, vertex::*};
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, ptr(&tri));
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[2u8; 4]);
    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glFinish() };
    /* the mock reports "a texture ... changed between the draw and kick 1" */
    assert_eq!(gl.error(), GL_NO_ERROR);
}
