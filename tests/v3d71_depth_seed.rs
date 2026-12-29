// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 7.1 table seeds depth texels the CPU wrote into the depth image it
//! keeps (src/v3d/table71.rs `seed_depth`, the 4.2 table's `seed_depth` in
//! src/v3d/backend.rs; issue #26815, refusal 5).
//!
//! A depth texture is drawn into once (so the GL core counts it as
//! rendered, src/gl/texture.rs `depth_texture_rendered`), then the CPU
//! writes all of its texels (`glTexSubImage2D`), and a depth-tested draw
//! follows. The GL core hands that draw the texels (`GlesDraw::depth_texels`,
//! texture.rs `depth_seed`); before, glue71 refused it with
//! "depth texels the CPU wrote are not seeded into the depth buffer yet".
//! Now the draw is recorded, and:
//!
//! * its job loads the kept image (a `Load Tile Buffer General` with the
//!   image's address in its generic tile list), so the draw tests against
//!   the texels;
//! * the image, as that job finds it, holds each texel's D24 value in bits
//!   31..8 of its word (stencil 0: the texture has none), at the pixel's
//!   offset in Mesa's UIF (no XOR) layout, computed here from
//!   v3d_tiling.c's `v3d_get_uif_pixel_offset` independently of the tiler
//!   the table calls.
//!
//! The rig and the case helpers are tests/v3d71_table_cases.rs's, included
//! as the module `cases` as v3d71_gl_zs_free.rs includes it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_depth_seed
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//!
//! ES 3.0 only: the depth texture is GL_DEPTH_COMPONENT32F, a sized float
//! depth format ES 2.0 does not have; under report-es2 the framebuffer is
//! not complete, so the file is out of an ES 2.0 build.
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
#![cfg(not(feature = "report-es2"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use std::ffi::c_void;

use cases::v3d71_table_rig::{all_allocs, kicks, log_lines, Kick, GPU_BASE, GPU_BYTES};
use cases::{gl, refusals, Gl};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::v3d::table71;

const SIZE: i32 = 64;

/// A kept 64x64 D24S8 buffer's allocation: 16 KiB and 4 KiB of alignment;
/// the image starts at its first 4 KiB boundary.
const KEPT_64: usize = 64 * 64 * 4 + 4096;

/// `Start Address of Generic Tile List` (code 20) and `Load Tile Buffer
/// General` (code 30, the Address field at bit 64 after the code byte), as
/// tests/v3d71_case59_draws.rs reads them.
const GENERIC_TILE_LIST: u8 = 20;
const LOAD: u8 = 30;
const ADDRESS_AT: usize = 1 + 8;

fn generic_tile_list(k: &Kick) -> Vec<u8> {
    let rcl = k.rcl();
    let word = |i: usize| u32::from_le_bytes(rcl[i..i + 4].try_into().unwrap());
    let (start, end) = (0..rcl.len().saturating_sub(8))
        .filter(|&i| rcl[i] == GENERIC_TILE_LIST)
        .map(|i| (word(i + 1), word(i + 5)))
        .find(|&(s, e)| s >= GPU_BASE && s < e && ((e - GPU_BASE) as usize) <= GPU_BYTES && e - s < 4096)
        .expect("the render list names no generic tile list");
    k.at(start, (end - start) as usize).to_vec()
}

fn loads(list: &[u8], address: u32) -> bool {
    (0..list.len().saturating_sub(ADDRESS_AT + 4))
        .any(|i| list[i] == LOAD && list[i + ADDRESS_AT..i + ADDRESS_AT + 4] == address.to_le_bytes())
}

/// v3d_tiling.c `v3d_get_uif_pixel_offset` at 4 bytes a pixel, no XOR:
/// 4x4-pixel utiles, 8x8-pixel UIF blocks of 256 bytes, columns of four
/// blocks across.
fn uif_offset(image_h: u32, x: u32, y: u32) -> usize {
    let (mb_x, mb_y) = (x / 8, y / 8);
    let (px, py) = (x % 8, y % 8);
    let mb_h = image_h.div_ceil(8);
    let mb_id = (mb_x / 4) * ((mb_h - 1) * 4) + mb_x + mb_y * 4;
    let tile = if py >= 4 { 128 } else { 0 } + if px >= 4 { 64 } else { 0 };
    (mb_id * 256 + tile + ((py % 4) * 4 + px % 4) * 4) as usize
}

/// The texel the CPU writes at (x, y): distinct per texel, a multiple of
/// 2^-12, so its D24 value is exact.
fn texel(x: u32, y: u32) -> f32 {
    (x + y * SIZE as u32) as f32 / 4096.0
}

fn d24(v: f32) -> u32 {
    (f64::from(v.clamp(0.0, 1.0)) * 16_777_215.0 + 0.5) as u32
}

#[test]
fn a_draw_after_a_depth_upload_loads_the_seeded_texels() {
    let _g = Gl::new();
    let n = (SIZE * SIZE) as usize;
    let ones = vec![1.0f32; n];
    let written: Vec<f32> = (0..SIZE as u32).flat_map(|y| (0..SIZE as u32).map(move |x| texel(x, y))).collect();
    // SAFETY: `_g`'s context is current; the pointers outlive the calls.
    unsafe {
        let (mut fbo, mut color, mut tex): (GLuint, GLuint, GLuint) = (0, 0, 0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT32F as GLint,
            SIZE,
            SIZE,
            0,
            GL_DEPTH_COMPONENT,
            GL_FLOAT,
            ones.as_ptr() as *const c_void,
        );
        glGenRenderbuffers(1, &mut color);
        glBindRenderbuffer(GL_RENDERBUFFER, color);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glUseProgram(gl::link_program());
        let mut v = cases::solid_quad(1.0, 0.0, 0.0, -0.5);
        v.extend(cases::solid_quad(0.0, 1.0, 0.0, 0.0));
        gl::upload(&v);
        glViewport(0, 0, SIZE, SIZE);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glClear(GL_COLOR_BUFFER_BIT);
        /* the texture is rendered into: its texels' later CPU write makes
         * them newer than the table's image */
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            SIZE,
            SIZE,
            GL_DEPTH_COMPONENT,
            GL_FLOAT,
            written.as_ptr() as *const c_void,
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        let before = kicks().len();
        glDrawArrays(GL_TRIANGLES, 6, 6);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        assert!(refusals().is_empty(), "{:?}", refusals());
        assert_eq!(table71::refused_draws(), 0, "{:?}", log_lines());

        let k = kicks();
        assert!(k.len() > before, "the draw after the upload is submitted: {:?}", log_lines());
        let job = &k[k.len() - 1];
        let images: Vec<u32> =
            all_allocs().into_iter().filter(|a| a.1 == KEPT_64 && !a.2).map(|a| a.0.next_multiple_of(4096)).collect();
        assert_eq!(images.len(), 1, "one kept depth image: {:x?}", all_allocs());
        let image = images[0];
        assert!(loads(&generic_tile_list(job), image), "the draw's job loads Z from the kept image {image:#x}");

        let bytes = job.at(image, SIZE as usize * SIZE as usize * 4);
        for y in 0..SIZE as u32 {
            for x in 0..SIZE as u32 {
                let at = uif_offset(SIZE as u32, x, y);
                let word = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
                assert_eq!(word, d24(texel(x, y)) << 8, "the image's word at ({x}, {y}): the texel's D24 value");
            }
        }
    }
}
