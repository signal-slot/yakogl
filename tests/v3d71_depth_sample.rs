// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A depth texture a 7.1 job rendered is sampled from the depth buffer the
//! job stored, in place: no CPU resolve, no tiled copy (src/v3d/table71.rs
//! `depth_sampled`, src/v3d/table71tex.rs `bind_depth`), and what cannot be
//! read there is resolved into the texels as before (`depth_resolve`).
//!
//! glmark2's `shadow` and `refract` render a depth texture and sample it in
//! the next pass. The GL core keeps a depth texture as R32F texels; it asks
//! the back end `samples_rendered_depth` and, on a no, has it write the
//! rendered depth into them. The depth itself is in the object's kept D24S8
//! image, UIF without XOR, depth in bits 31..8 (Mesa 26.2.1
//! v3dx_format_table.c:149-150: D24S8 stored, DEPTH24_X8 sampled).
//!
//! Checked through the GL core's entry points on the rig
//! (tests/v3d71_table_rig, through tests/v3d71_table_cases.rs). The rig runs
//! no GPU, so a test writes the words a depth job would have stored, at
//! Mesa's UIF pixel offsets computed here from v3d_tiling.c:157
//! `v3d_get_uif_pixel_offset`, with a stencil byte that must not reach the
//! depth. What the texture unit reads is decoded from the texture record in
//! the sampling job's own memory: its base, type, UIF flags and swizzle.
//!
//! * the direct path: the values, against the CPU resolve of the same image,
//!   at sizes where Mesa's own layout is padded, XORed, UB-linear or LT;
//!   the order of the jobs; the image alive in every job that samples it;
//!   a shadow sampler's compare;
//! * each fallback: depth only cleared, a size that is not the image's,
//!   texels the CPU writes, an incomplete texture, an image that is gone.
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

use cases::v3d71_table_rig::{
    all_allocs, gpu_read, gpu_write, is_live, kicks, log_lines, logs_with, Kick, GPU_BASE, GPU_BYTES,
};
use cases::{gl, refusals, Gl};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::v3d::{table71, table71tex};

const SIZE: i32 = 64;

/// The texture record's Texture type of a D24S8 image (v3d_packet.xml:357).
const DEPTH24_X8: u32 = 24;
/// The log line a board run looks for.
const DIRECT_LINE: &str = "depth texture is sampled from its depth buffer (DEPTH24_X8): no CPU resolve, no tiled copy";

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

/// The D24 value the "GPU" stored at (x, y): distinct per pixel up to 64x64,
/// spread over the range.
fn d24_at(x: u32, y: u32) -> u32 {
    ((x + y * 64) * 4093) & 0xff_ffff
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
unsafe fn sample_program(vs: &str, fs: &str) -> GLuint {
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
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
unsafe fn depth_fbo(w: i32, h: i32) -> (GLuint, GLuint) {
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
        w,
        h,
        0,
        GL_DEPTH_COMPONENT,
        GL_UNSIGNED_INT,
        core::ptr::null(),
    );
    glGenRenderbuffers(1, &mut color);
    glBindRenderbuffer(GL_RENDERBUFFER, color);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, w, h);
    (fbo, tex)
}

/// The depth pass: a cleared, depth-tested quad into the bound framebuffer,
/// recorded and not submitted. The program and the quad stay bound.
unsafe fn depth_pass() {
    glUseProgram(gl::link_program());
    gl::upload(&cases::solid_quad(1.0, 0.0, 0.0, 0.25));
    glEnable(GL_DEPTH_TEST);
    glDepthFunc(GL_LESS);
    glClearDepthf(1.0);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES, 0, 6);
}

/// The kept image of the `w` x `h` depth texture: the first block of its
/// size after the table's five job arenas (the window's own depth buffer
/// comes with the first draw into the window). UIF pads to 32 pixels across
/// and 8 down, and the image starts at its block's first 4 KiB boundary.
fn kept_image(w: i32, h: i32) -> u32 {
    let bytes = ((w as usize).next_multiple_of(32) * (h as usize).next_multiple_of(8)) * 4 + 4096;
    let block = all_allocs().into_iter().skip(5).find(|a| a.1 == bytes && !a.2);
    block.unwrap_or_else(|| panic!("no kept depth image: {:x?}", all_allocs())).0.next_multiple_of(4096)
}

/// What the depth job's Z store leaves in the image on the GPU: D24 in bits
/// 31..8, a stencil byte below it.
fn gpu_stores(image: u32, w: i32, h: i32) {
    for y in 0..h as u32 {
        for x in 0..w as u32 {
            gpu_write(image + uif_offset(h as u32, x, y) as u32, &(d24_at(x, y) << 8 | 0xa5).to_le_bytes());
        }
    }
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(refusals().is_empty(), "{what}: {:?}", refusals());
    assert_eq!(table71::refused_draws(), 0, "{what}: {:?}", log_lines());
}

/// Bind the window and what samples `tex` on unit 0.
unsafe fn sampling_state(tex: GLuint) {
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glViewport(0, 0, SIZE, SIZE);
    glDisable(GL_DEPTH_TEST);
    glUseProgram(sample_program(SAMPLE_VS, SAMPLE_FS));
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, tex);
}

/// The window draws a quad that samples `tex`: the sampling job.
unsafe fn sample(tex: GLuint) -> Kick {
    sampling_state(tex);
    let before = kicks().len();
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    no_errors("the sampling draw");
    let k = kicks();
    assert!(k.len() > before, "the sampling draw is submitted: {:?}", log_lines());
    k[k.len() - 1].clone()
}

/// The texture and the sampler record of a job's one textured draw: the
/// start of the table's record arena.
fn records(job: &Kick) -> ([u32; 6], [u32; 6]) {
    let arena = all_allocs().iter().find(|a| a.1 == table71::RECS_BYTES).expect("the record arena").0;
    let words = |at| core::array::from_fn(|i| u32::from_le_bytes(job.at(at + 4 * i as u32, 4).try_into().unwrap()));
    (words(arena), words(arena + 24))
}

/// Bits `start..start + size` of a record (v3d_packet.xml's numbering).
fn field(r: &[u32; 6], start: u32, size: u32) -> u32 {
    (0..size).fold(0, |v, i| v | (r[((start + i) / 32) as usize] >> ((start + i) % 32) & 1) << i)
}

/// The depth the texture unit reads at each texel through `rec`
/// (v3d_packet.xml:1633-1707, 7.1's Texture Shader State): one level of
/// DEPTH24_X8 texels, strictly UIF, the padding and XOR the record's own.
fn depth_through(job: &Kick, rec: &[u32; 6], w: i32, h: i32) -> Vec<f32> {
    assert_eq!(field(rec, 100, 7), DEPTH24_X8, "Texture type");
    assert_eq!((field(rec, 58, 14), field(rec, 72, 14), field(rec, 86, 14)), (w as u32, h as u32, 1), "the size");
    assert_eq!((field(rec, 120, 4), field(rec, 124, 4)), (0, 0), "Max Level, Base Level");
    assert_eq!((field(rec, 134, 1), field(rec, 107, 1)), (1, 1), "Level 0 is strictly UIF, Extended");
    assert_eq!(field(rec, 132, 1), 0, "Level 0 XOR enable");
    assert_eq!(field(rec, 0, 6), 0, "no transfer function, no flips");
    let padded_h = (h as u32).next_multiple_of(8) + 8 * field(rec, 128, 4);
    let mut out = Vec::new();
    for y in 0..h as u32 {
        for x in 0..w as u32 {
            let at = rec[0] + uif_offset(padded_h, x, y) as u32;
            out.push(depth_of(u32::from_le_bytes(job.at(at, 4).try_into().unwrap()) >> 8));
        }
    }
    out
}

fn stored_depths(w: i32, h: i32) -> Vec<f32> {
    (0..h as u32).flat_map(|y| (0..w as u32).map(move |x| depth_of(d24_at(x, y)))).collect()
}

/// The table's id of the rendered depth texture: the one id it answers yes
/// for at `w` x `h` (the GL core's form, a serial with bit 30).
fn rendered_id(w: u32, h: u32) -> u32 {
    let ids: Vec<u32> = (1..4096).map(|n| 0x4000_0000 | n).filter(|&id| table71::depth_sampled(id, w, h)).collect();
    assert_eq!(ids.len(), 1, "one depth texture holds rendered depth");
    ids[0]
}

/// The CPU resolve of `id`: (its answer, the texels).
fn resolve(id: u32, w: u32, h: u32) -> (i32, Vec<f32>) {
    let mut out = vec![-1.0f32; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats.
    let rc = unsafe { table71::v3d71_depth_resolve(id, out.as_mut_ptr(), w, h, w) };
    (rc, out)
}

/// The live tiled copies of `tex`-sized R32F texels: (the GL core's texels,
/// the copy as `job` found it), when the draw sampled a copy.
fn copied(job: &Kick, n: usize) -> (Vec<f32>, Vec<f32>) {
    let copies: Vec<_> = table71::texture_copies().into_iter().filter(|c| !c.dead && c.bytes >= n * 4).collect();
    assert_eq!(copies.len(), 1, "one live copy of the depth texture's texels");
    let c = &copies[0];
    let floats = |b: &[u8]| -> Vec<f32> { b.as_chunks::<4>().0.iter().map(|w| f32::from_le_bytes(*w)).collect() };
    (floats(&gpu_read(c.base_gpu as u32, n * 4)), floats(job.at(c.gpu, c.bytes)))
}

/// The direct path at a size: the record leads to every stored depth, the
/// values the CPU resolve gives, and nothing was resolved or copied. The
/// sizes: 64x64 (UIF in Mesa's layout too), 64x256 (Mesa XORs it), 64x216
/// (Mesa pads it by 5 block rows), 20x12, 16x16 (UB-linear), 4x4 (LT).
#[test]
fn a_rendered_depth_texture_is_sampled_from_its_depth_buffer() {
    for (w, h) in [(64, 64), (64, 256), (64, 216), (20, 12), (16, 16), (4, 4)] {
        let _g = Gl::new();
        // SAFETY: `_g`'s context is current; the pointers outlive the calls.
        unsafe {
            let (_fbo, tex) = depth_fbo(w, h);
            depth_pass();
            glFlush();
            no_errors("the depth pass");
            let image = kept_image(w, h);
            let k = kicks();
            assert!(stores_z(&generic_tile_list(&k[k.len() - 1]), image), "{w}x{h}: the job stores Z into the image");
            gpu_stores(image, w, h);

            for frame in 1..=2 {
                let job = sample(tex);
                let (rec, _) = records(&job);
                assert_eq!(rec[0], image, "{w}x{h}: the record's base is the kept image");
                assert!(depth_through(&job, &rec, w, h) == stored_depths(w, h), "{w}x{h}: every texel's stored depth");
                assert_eq!(table71::sampled_by(kicks().len() as u32), Some(vec![image]));
                assert_eq!(table71::texture_copies(), vec![], "{w}x{h}: no tiled copy");
                assert_eq!(table71::depth_samples(), (frame, 0, 0), "{w}x{h}: in place, never resolved");
            }
            assert_eq!(logs_with(DIRECT_LINE).len(), 1, "one line a depth buffer: {:?}", log_lines());
            assert!(logs_with(DIRECT_LINE)[0].contains(&format!("a {w}x{h} depth")), "{:?}", log_lines());

            let (rc, texels) = resolve(rendered_id(w as u32, h as u32), w as u32, h as u32);
            assert_eq!(rc, 0);
            assert!(texels == stored_depths(w, h), "{w}x{h}: the CPU resolve gives the same values");
        }
    }
}

/// The swizzle is the one the texels' R32F record has: (d, d, d, 1) for
/// ES 2.0's luminance, (d, 0, 0, 1) in ES 3.0 (v3d_packet.xml:1673-1684:
/// zero 0, one 1, red 2).
#[test]
fn the_swizzle_is_the_texels_own() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let (fbo, tex) = depth_fbo(SIZE, SIZE);
        depth_pass();
        let (direct, _) = records(&sample(tex));
        assert_eq!(table71::depth_samples(), (1, 0, 0));
        /* the same texture with its depth cleared in the tile buffer alone
         * (colour and depth together): the texels */
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        let (texels, _) = records(&sample(tex));
        assert_eq!(table71::depth_samples(), (1, 1, 0));
        assert_ne!(field(&texels, 100, 7), DEPTH24_X8);
        assert_eq!(field(&direct, 108, 12), field(&texels, 108, 12), "R, G, B and A");
    }
}

/// No glFlush between the passes: the queued depth job is submitted before
/// the job that samples it, a canvas already open or not, and the next
/// frame's depth job after it.
#[test]
fn the_depth_job_goes_before_the_draw_that_samples_it() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let (fbo, tex) = depth_fbo(SIZE, SIZE);
        for _ in 0..2 {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            depth_pass();
            sampling_state(tex);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glDrawArrays(GL_TRIANGLES, 0, 6);
        }
        glFinish();
        no_errors("two frames");
        let image = kept_image(SIZE, SIZE);
        let jobs: Vec<(bool, bool)> = kicks()
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let samples = table71::sampled_by(i as u32 + 1).is_some_and(|s| s.contains(&image));
                (stores_z(&generic_tile_list(k), image), samples)
            })
            .collect();
        assert_eq!(
            jobs,
            [(true, false), (false, true), (true, false), (false, true)],
            "(stores the depth, samples it)"
        );
        assert_eq!(table71::depth_samples(), (4, 0, 0));
    }
}

/// The texture is deleted with the draw that samples it still queued: the
/// job goes with the image live, is waited for, and then the image is freed.
#[test]
fn the_image_outlives_the_job_that_samples_it() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let (fbo, tex) = depth_fbo(SIZE, SIZE);
        depth_pass();
        sampling_state(tex);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        let image = kept_image(SIZE, SIZE);
        let before = kicks().len();
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
        glFinish();
        no_errors("the delete");
        let k = kicks();
        assert_eq!(k.len(), before + 1, "the queued draw is submitted");
        assert_eq!(table71::sampled_by(k.len() as u32), Some(vec![image]));
        let held = |&(a, n): &(u32, usize)| image >= a && ((image - a) as usize) < n;
        assert!(k[k.len() - 1].live.iter().any(held), "the image is live in the job that samples it");
        assert!(!is_live(image), "and freed after it");
    }
}

/// An ES 3.0 shadow sampler compares against the image: the depth type, and
/// the sampler record's Depth Compare Function (bits 4..6) GL's own.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_shadow_sampler_compares_in_place() {
    const VS: &str = "#version 300 es
in vec4 a_pos;
in vec2 a_uv;
out vec2 v_uv;
void main() { gl_Position = a_pos; v_uv = a_uv; }
\0";
    const FS: &str = "#version 300 es
precision mediump float;
uniform highp sampler2DShadow u_depth;
in vec2 v_uv;
out vec4 color;
void main() { color = vec4(texture(u_depth, vec3(v_uv, 0.5))); }
\0";
    for (func, code) in [(GL_LEQUAL, 3), (GL_GREATER, 4)] {
        let _g = Gl::new();
        // SAFETY: `_g`'s context is current.
        unsafe {
            let (_fbo, tex) = depth_fbo(SIZE, SIZE);
            depth_pass();
            sampling_state(tex);
            glUseProgram(sample_program(VS, FS));
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, func as GLint);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            glFinish();
            no_errors("the shadow draw");
            let k = kicks();
            let (rec, smp) = records(&k[k.len() - 1]);
            assert_eq!((rec[0], field(&rec, 100, 7)), (kept_image(SIZE, SIZE), DEPTH24_X8));
            assert_eq!(field(&smp, 4, 3), code, "Depth Compare Function of {func:#x}");
            assert_eq!(table71::depth_samples(), (1, 0, 0));
        }
    }
}

/* ---- the fallbacks --------------------------------------------------------------------- */

#[test]
fn a_depth_texture_only_cleared_samples_the_clear_value() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let (_fbo, tex) = depth_fbo(SIZE, SIZE);
        glUseProgram(gl::link_program());
        gl::upload(&cases::solid_quad(1.0, 0.0, 0.0, 0.25));
        /* the colour draw leaves depth alone: the plane is TLB-cleared,
         * not stored (zskeep71: history Cleared) */
        glDisable(GL_DEPTH_TEST);
        glClearDepthf(0.375);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFlush();
        no_errors("the clear");

        let job = sample(tex);
        let (texels, copy) = copied(&job, (SIZE * SIZE) as usize);
        assert!(texels.iter().all(|&v| v == 0.375), "every texel is the clear value: {:?}", &texels[..4]);
        assert!(copy.contains(&0.375), "the sampling job's copy holds the clear value");
        assert_eq!(table71::depth_samples(), (0, 1, 0), "resolved, not sampled in place");
        assert!(logs_with(DIRECT_LINE).is_empty());
    }
}

/// The answer is no at any size but the image's, and the resolve still
/// gives the depth there; no for an object the table has no depth of.
#[test]
fn another_size_or_object_is_not_sampled_in_place() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let _ = depth_fbo(SIZE, SIZE);
        depth_pass();
        glFinish();
        gpu_stores(kept_image(SIZE, SIZE), SIZE, SIZE);
        let id = rendered_id(64, 64);
        for (w, h) in [(64, 32), (32, 64), (128, 64), (63, 64)] {
            assert!(!table71::depth_sampled(id, w, h), "{w}x{h}");
        }
        assert!(!table71::depth_sampled(0, 64, 64));
        assert!(!table71::depth_sampled(id + 1000, 64, 64));
        let (rc, texels) = resolve(id, 64, 32);
        assert!(rc == 0 && texels == stored_depths(64, 32), "the resolve of the smaller size");
    }
}

/// A draw on the depth buffer is still queued: the history is not whole, so
/// the table itself says no, and the resolve submits it.
#[test]
fn queued_depth_is_not_answered_for() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        let _ = depth_fbo(SIZE, SIZE);
        depth_pass();
        glFinish();
        let id = rendered_id(64, 64);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        assert!(!table71::depth_sampled(id, 64, 64), "a draw into it is queued");
        let before = kicks().len();
        assert_eq!(resolve(id, 64, 64).0, 0);
        assert_eq!(kicks().len(), before + 1, "the resolve submits it");
        assert!(table71::depth_sampled(id, 64, 64));
    }
}

/// The CPU writes one texel of a depth texture that was sampled in place:
/// the rendered depth is resolved into the texels first, and the next draw
/// samples the texels.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_cpu_write_of_the_texels_resolves_them_first() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current; the pointer outlives the call.
    unsafe {
        let (_fbo, tex) = depth_fbo(SIZE, SIZE);
        depth_pass();
        glFlush();
        gpu_stores(kept_image(SIZE, SIZE), SIZE, SIZE);
        sample(tex);
        assert_eq!(table71::depth_samples(), (1, 0, 0));
        let one = u32::MAX;
        let px = &one as *const u32 as *const core::ffi::c_void;
        glTexSubImage2D(GL_TEXTURE_2D, 0, 5, 3, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, px);
        no_errors("the upload");
        let (texels, copy) = copied(&sample(tex), (SIZE * SIZE) as usize);
        let mut want = stored_depths(SIZE, SIZE);
        want[3 * SIZE as usize + 5] = 1.0;
        assert!(texels == want, "the resolved depth, and the texel the CPU wrote");
        assert!(want.iter().all(|v| copy.contains(v)), "the sampling job's copy holds them");
        assert_eq!(table71::depth_samples(), (1, 1, 0));
    }
}

/// An incomplete texture samples the stand-in (ES 2.0 3.7.10), whatever
/// depth was rendered into it.
#[test]
fn an_incomplete_texture_is_not_sampled_in_place() {
    let b = yakogl::backend::GlesTextureBind { depth_id: 0x4000_0001, ..yakogl::backend::GlesTextureBind::ZERO };
    assert!(table71tex::samples_depth_image(&b));
    assert!(!table71tex::samples_depth_image(&yakogl::backend::GlesTextureBind { incomplete: 1, ..b }));
    assert!(!table71tex::samples_depth_image(&yakogl::backend::GlesTextureBind { depth_id: 0, ..b }));
}

/// A binding that names rendered depth with no image to read is refused by
/// name: its texels are stale, so no copy of them is made.
#[test]
fn a_binding_without_its_image_is_refused_by_name() {
    let b = yakogl::backend::GlesTextureBind {
        format: yakogl::backend::GLES_TEXFMT_R32F,
        depth_id: 0x4000_0001,
        width: 64,
        height: 64,
        layers: 1,
        ..yakogl::backend::GlesTextureBind::ZERO
    };
    let r = table71tex::bind_depth(&b, None, Some(1), 71, 10).expect_err("refused");
    assert_eq!(r.reason.to_string(), table71tex::REF_DEPTH_ID);
    /* a program that reads the TMU's 16-bit output does not fit the format */
    let image = table71tex::DepthImage71 { address: GPU_BASE, bytes: 64 * 64 * 4, ub_pad: 0 };
    assert!(table71tex::bind_depth(&b, Some(image), Some(1), 71, 10).is_ok());
    assert!(table71tex::bind_depth(&b, Some(image), Some(0), 71, 10).is_err());
}
