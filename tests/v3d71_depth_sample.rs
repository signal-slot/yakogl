// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A depth texture a 7.1 job rendered is sampled with the depth the job
//! stored (src/v3d/table71.rs `depth_resolve`; plan #593 item
//! depth-sample71, the glmark2 survey's cause N1 for `shadow` and
//! `refract`).
//!
//! glmark2's shadow map is a GL_DEPTH_COMPONENT/GL_UNSIGNED_INT texture at
//! an FBO's depth attachment, sampled by a later pass. The GL core keeps a
//! depth texture as R32F texels and, before a draw samples one a kick
//! rendered, asks the back end to write the rendered depth into them
//! (src/gl/texture.rs `resolve_depth`, `backend::depth_resolve`). The 7.1
//! table had no `depth_resolve` entry, so the GL core was answered "nothing
//! kept" and the draw sampled the texels as glTexImage2D left them: zeros.
//! The depth itself was stored (zskeep71 stores a written plane of a kept
//! target), into the object's kept D24S8 image, UIF without XOR, depth in
//! bits 31..8 (Mesa 26.2.1 v3dx_format_table.c:149, S8_UINT_Z24_UNORM is
//! D24S8 stored, DEPTH24_X8 sampled; v3dx_rcl.c:115-145 and :285-310 store
//! Z of the zsbuf with `store_general`).
//!
//! Checked, through the GL core's entry points on the rig
//! (tests/v3d71_table_rig, included through tests/v3d71_table_cases.rs as
//! v3d71_depth_seed.rs does):
//!
//! * the depth pass's job stores Z (`Store Tile Buffer General`, buffer Z or
//!   Z+Stencil) to the texture's kept image, UIF (no XOR);
//! * the image is then given the D24 words a GPU would have stored (the rig
//!   runs no GPU), at Mesa's UIF pixel offsets computed here from
//!   v3d_tiling.c:157 `v3d_get_uif_pixel_offset` independently of the tiler
//!   the table calls, with a stencil byte that must not reach the depth;
//! * a draw then samples the texture: no refusal, no GL error, the
//!   texture's R32F texels hold each word's bits 31..8 / (2^24 - 1), and the
//!   tiled copy the sampling job reads holds every one of those values;
//! * a depth texture only cleared (its plane not stored, history Cleared)
//!   samples the clear value.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_depth_sample
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use std::collections::BTreeSet;

use cases::v3d71_table_rig::{all_allocs, gpu_read, gpu_write, kicks, log_lines, Kick, GPU_BASE, GPU_BYTES};
use cases::{gl, refusals, Gl};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::v3d::table71;

const SIZE: i32 = 64;
const N: usize = (SIZE * SIZE) as usize;

/// A kept 64x64 D24S8 buffer's allocation: 16 KiB and 4 KiB of alignment;
/// the image starts at its first 4 KiB boundary.
const KEPT_64: usize = 64 * 64 * 4 + 4096;

/// `Start Address of Generic Tile List` (code 20) and `Store Tile Buffer
/// General` (code 29: Buffer to Store in bits 0..3, Memory Format in 4..6,
/// the Address at bit 64; Mesa's v3d_packet.xml:491-525).
const GENERIC_TILE_LIST: u8 = 20;
const STORE: u8 = 29;
const ADDRESS_AT: usize = 1 + 8;
const BUFFER_Z: u8 = 9;
const BUFFER_ZS: u8 = 11;
const UIF_NO_XOR: u8 = 4;

const SAMPLE_VS: &str = "#version 100
attribute vec4 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() { gl_Position = a_pos; v_uv = a_uv; }
\0";
const SAMPLE_FS: &str = "#version 100
precision mediump float;
uniform sampler2D u_depth;
varying vec2 v_uv;
void main() { gl_FragColor = texture2D(u_depth, v_uv); }
\0";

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

/// The list stores buffer Z (or Z+Stencil) to `address`, UIF without XOR.
fn stores_z(list: &[u8], address: u32) -> bool {
    (0..list.len().saturating_sub(ADDRESS_AT + 4)).any(|i| {
        list[i] == STORE
            && matches!(list[i + 1] & 0xf, BUFFER_Z | BUFFER_ZS)
            && (list[i + 1] >> 4) & 7 == UIF_NO_XOR
            && list[i + ADDRESS_AT..i + ADDRESS_AT + 4] == address.to_le_bytes()
    })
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

/// The D24 value the "GPU" stored at (x, y): distinct per pixel, spread
/// over the range.
fn d24_at(x: u32, y: u32) -> u32 {
    (x + y * SIZE as u32) * 4093
}

/// The R32F texel a D24 value is sampled as.
fn depth_of(d24: u32) -> f32 {
    (f64::from(d24) / 16_777_215.0) as f32
}

unsafe fn compile(ty: GLenum, src: &str) -> GLuint {
    let s = glCreateShader(ty);
    let p = src.as_ptr() as *const GLchar;
    glShaderSource(s, 1, &p, core::ptr::null());
    glCompileShader(s);
    let mut ok: GLint = 0;
    glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
    assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
    s
}

/// The sampling pass's program: position at 0, uv at 2 (gl::upload's
/// arrays), the texture on unit 0.
unsafe fn sample_program() -> GLuint {
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, SAMPLE_VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, SAMPLE_FS));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 2, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the sampling program did not link: {:?}", log_lines());
    prog
}

/// glmark2's shadow map: a depth texture of GL_UNSIGNED_INT with no pixels
/// at the depth attachment of an FBO with a colour renderbuffer. The test
/// build reports ES 3.0, where glmark2-es2's unsized GL_DEPTH_COMPONENT
/// (GL_OES_depth_texture, a `report-es2` build) is the sized
/// GL_DEPTH_COMPONENT24: the same R32F texels and the same kept image.
unsafe fn depth_fbo() -> (GLuint, GLuint) {
    let (mut fbo, mut color, mut tex): (GLuint, GLuint, GLuint) = (0, 0, 0);
    glGenTextures(1, &mut tex);
    glBindTexture(GL_TEXTURE_2D, tex);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_DEPTH_COMPONENT24 as GLint,
        SIZE,
        SIZE,
        0,
        GL_DEPTH_COMPONENT,
        GL_UNSIGNED_INT,
        core::ptr::null(),
    );
    glGenRenderbuffers(1, &mut color);
    glBindRenderbuffer(GL_RENDERBUFFER, color);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, SIZE, SIZE);
    (fbo, tex)
}

/// The window draws a quad that samples `tex`; the copy the table made of
/// its texels for that draw: (the GL core's texels, the copy as the
/// sampling job found it).
unsafe fn sample(tex: GLuint) -> (Vec<f32>, Vec<f32>) {
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glViewport(0, 0, SIZE, SIZE);
    glDisable(GL_DEPTH_TEST);
    glUseProgram(sample_program());
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, tex);
    let before = kicks().len();
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    assert!(refusals().is_empty(), "{:?}", refusals());
    assert_eq!(table71::refused_draws(), 0, "{:?}", log_lines());
    let k = kicks();
    assert!(k.len() > before, "the sampling draw is submitted: {:?}", log_lines());
    let job = &k[k.len() - 1];
    let copies: Vec<_> = table71::texture_copies().into_iter().filter(|c| !c.dead && c.bytes >= N * 4).collect();
    assert_eq!(copies.len(), 1, "one live copy of the depth texture's texels");
    let c = &copies[0];
    let floats = |b: &[u8]| -> Vec<f32> { b.as_chunks::<4>().0.iter().map(|w| f32::from_le_bytes(*w)).collect() };
    let texels = floats(&gpu_read(c.base_gpu as u32, N * 4));
    let copy = floats(job.at(c.gpu, c.bytes));
    (texels, copy)
}

#[test]
fn a_rendered_depth_texture_samples_the_depth_its_job_stored() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current; the pointers outlive the calls.
    unsafe {
        let (_fbo, tex) = depth_fbo();
        glUseProgram(gl::link_program());
        gl::upload(&cases::solid_quad(1.0, 0.0, 0.0, 0.25));
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        let before = kicks().len();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        assert!(refusals().is_empty(), "{:?}", refusals());

        let k = kicks();
        assert!(k.len() > before, "the depth pass is submitted: {:?}", log_lines());
        let images: Vec<u32> =
            all_allocs().into_iter().filter(|a| a.1 == KEPT_64 && !a.2).map(|a| a.0.next_multiple_of(4096)).collect();
        assert_eq!(images.len(), 1, "one kept depth image: {:x?}", all_allocs());
        let image = images[0];
        assert!(
            stores_z(&generic_tile_list(&k[k.len() - 1]), image),
            "the depth pass's job stores Z into the texture's kept image {image:#x}"
        );

        /* what the job's Z store leaves in the image on the GPU: D24 in
         * bits 31..8, a stencil byte below it */
        let mut bytes = vec![0u8; N * 4];
        for y in 0..SIZE as u32 {
            for x in 0..SIZE as u32 {
                let at = uif_offset(SIZE as u32, x, y);
                bytes[at..at + 4].copy_from_slice(&(d24_at(x, y) << 8 | 0xa5).to_le_bytes());
            }
        }
        gpu_write(image, &bytes);

        let (texels, copy) = sample(tex);
        let mut want = BTreeSet::new();
        for y in 0..SIZE as u32 {
            for x in 0..SIZE as u32 {
                let v = depth_of(d24_at(x, y));
                assert_eq!(texels[(y * SIZE as u32 + x) as usize], v, "the texel at ({x}, {y}): the stored depth");
                want.insert(v.to_bits());
            }
        }
        let have: BTreeSet<u32> = copy.iter().map(|v| v.to_bits()).collect();
        let missing = want.difference(&have).count();
        assert_eq!(missing, 0, "the sampling job's copy holds every stored depth ({missing} missing)");
    }
}

#[test]
fn a_depth_texture_only_cleared_samples_the_clear_value() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let (_fbo, tex) = depth_fbo();
        glUseProgram(gl::link_program());
        gl::upload(&cases::solid_quad(1.0, 0.0, 0.0, 0.25));
        /* the colour draw leaves depth alone: the plane is TLB-cleared,
         * not stored (zskeep71: history Cleared) */
        glDisable(GL_DEPTH_TEST);
        glClearDepthf(0.375);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());

        let (texels, copy) = sample(tex);
        assert!(texels.iter().all(|&v| v == 0.375), "every texel is the clear value: {:?}", &texels[..4]);
        assert!(copy.contains(&0.375), "the sampling job's copy holds the clear value");
    }
}
