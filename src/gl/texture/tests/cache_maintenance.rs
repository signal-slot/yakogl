// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cache maintenance.

use super::*;

#[test]
fn tex_image_flushes_the_rows_it_wrote() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(8));
    let gpu = tex_mem(&gl, name).gpu;
    /* the clear of the fresh storage, then the upload */
    /* 4x2 (32 bytes), 2x1 (8), 1x1 (4: one texel, not a pair) */
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 44 }, CacheOp::Flush { gpu, off: 0, len: 32 }]);
    /* odd width: rows 6 texels apart, the last row ends at its last texel */
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(15));
    let gpu = tex_mem(&gl, name).gpu;
    assert_eq!(
        gl.cache_ops(),
        [CacheOp::Flush { gpu, off: 0, len: 72 }, CacheOp::Flush { gpu, off: 0, len: (2 * 6 + 5) * 4 }]
    );
    assert_eq!(gl.unflushed(gpu, 72), None);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn tex_image_of_a_mip_level_flushes_that_level() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let gpu = tex_mem(&gl, name).gpu;
    let size = tex_mem(&gl, name).size;
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: size }], "no pixels: only the clear");
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 64, len: 16 }]);
    assert_eq!(gl.gpu_bytes(gpu + 64, 16), ramp(4));
}

#[test]
fn tex_sub_image_flushes_exactly_its_rectangle() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    gl.cache_ops();
    tex_sub_image(0, 1, 2, 2, 1, GL_RGBA, &ramp(2));
    let gpu = tex_mem(&gl, name).gpu;
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: (2 * 4 + 1) * 4, len: 8 }]);
    tex_sub_image(0, 0, 1, 3, 2, GL_RGBA, &ramp(6));
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 16, len: (4 + 3) * 4 }]);
    assert_eq!(gl.unflushed(gpu, 64), None);
}

#[test]
fn compressed_uploads_flush_the_block_grid() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    compressed_image(GL_COMPRESSED_RGB8_ETC2, 8, 8, &blocks(4, 8));
    let gpu = tex_mem(&gl, name).gpu;
    /* the clear of the fresh storage (the whole chain), then the upload (level 0) */
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 56 }, CacheOp::Flush { gpu, off: 0, len: 32 }]);
    // SAFETY: 8 bytes of block data.
    unsafe {
        glCompressedTexSubImage2D(GL_TEXTURE_2D, 0, 4, 4, 4, 4, GL_COMPRESSED_RGB8_ETC2, 8, ptr(&[9u8; 8]));
    }
    assert_eq!(gl.cache_ops(), [CacheOp::Flush { gpu, off: 0, len: 32 }]);
    assert_eq!(gl.gpu_bytes(gpu + 24, 8), [9; 8], "block (1,1) is twiddle index 3");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn generate_mipmap_invalidates_the_chain_then_flushes_it() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    let m = tex_mem(&gl, name);
    gl.cache_ops();
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(
        gl.cache_ops(),
        [CacheOp::Invd { gpu: m.gpu, off: 0, len: m.size }, CacheOp::Flush { gpu: m.gpu, off: 0, len: m.size }]
    );
    assert_eq!(gl.unflushed(m.gpu, m.size), None);
    assert_eq!(gl.gpu_bytes(m.gpu + 64, 20), [0; 20], "the levels reach the GPU");
}

#[test]
fn generate_mipmap_filters_what_the_gpu_rendered_into_level_0() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    let m = tex_mem(&gl, name);
    gl.gpu_render(m.gpu, &[40; 64]); /* the texture was a render target */
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.gpu_bytes(m.gpu + 64, 16), [40; 16]);
    assert_eq!(gl.gpu_bytes(m.gpu + 80, 4), [40; 4]);
}

#[test]
fn a_draw_samples_only_published_texels() {
    let gl = TestGl::new(16, 16);
    let prog = gl.program("uv.vert", "texture.frag");
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let name = new_tex();
    tex_image(0, 3, 2, GL_RGB, GL_UNSIGNED_BYTE, &[7u8; 18]);
    // SAFETY: plain GL calls; `tri` outlives the draw.
    unsafe {
        use crate::gl::{draw::*, program::*, vertex::*};
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, ptr(&tri));
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        /* respecified while the frame is recorded: fresh storage, the kick keeps the old texels */
        tex_image(0, 3, 2, GL_RGB, GL_UNSIGNED_BYTE, &[8u8; 18]);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        crate::gl::state::glFinish();
    }
    let d = gl.draws();
    assert_eq!(d.len(), 2);
    let (a, b) = (d[0].draw.textures[0].base_gpu, d[1].draw.textures[0].base_gpu);
    assert_ne!(a, b);
    assert_eq!(gl.gpu_bytes(a, 4), [7, 7, 7, 255]);
    assert_eq!(gl.gpu_bytes(b, 4), [8, 8, 8, 255]);
    assert_eq!(gl.ctx().objs().textures[name as usize].last_use, 1);
}
