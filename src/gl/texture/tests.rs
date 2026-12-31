// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tests of texture.rs: what they share; each topic is a file of tests/.

use super::*;
#[cfg_attr(feature = "report-es2", allow(unused_imports))]
use crate::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use crate::gl::framebuffer::{glBindFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers};
use crate::gl::state::glPixelStorei;
use crate::testutil::{CacheOp, MemEvent, TestGl, HEAP_DATA};
use std::vec;
use std::vec::Vec;

mod attach_external;
mod bgra8888;
mod cache_maintenance;
mod convert_row;
mod copyteximage;
mod cube_array_float;
mod cube_completeness;
mod delete;
mod es3_unavailable;
mod etc1_at_upload;
mod generate_mipmap;
mod half_unorm;
mod layout_arithmetic;
mod mip_chain_layout;
mod mip_filters;
mod names_binding;
mod negative_api_errors;
mod no_cpu_view;
mod own_kicks;
mod parameters;
mod round2_regressions;
mod share_group;
mod source_sizes;
mod src_row_bytes;
mod storage_reallocation;
mod teximage_errors;
mod teximage_uploads;
mod texstorage;
mod texsubimage;
mod volume;

fn ptr<T>(v: &[T]) -> *const c_void {
    v.as_ptr() as *const c_void
}

fn u16_bytes(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|p| p.to_ne_bytes()).collect()
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|p| p.to_ne_bytes()).collect()
}

/// convert_row of `w` texels into a fresh buffer.
fn conv(src: &[u8], w: u32, format: GLenum, type_: GLenum) -> Vec<u8> {
    let mut dst = vec![0xAAu8; w as usize * 4];
    convert_row(&mut dst, src, w, format, type_);
    dst
}

/// A new texture name bound to TEXTURE_2D of the active unit.
fn new_tex() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
    }
    assert_ne!(name, 0);
    name
}

fn tex_image(level: GLint, w: GLsizei, h: GLsizei, format: GLenum, type_: GLenum, data: &[u8]) {
    let p = if data.is_empty() { core::ptr::null() } else { ptr(data) };
    // SAFETY: `data` holds the image the caller sized for (format, type, unpack state), or is null.
    unsafe { glTexImage2D(GL_TEXTURE_2D, level, format as GLint, w, h, 0, format, type_, p) };
}

fn tex_sub_image(level: GLint, x: GLint, y: GLint, w: GLsizei, h: GLsizei, format: GLenum, data: &[u8]) {
    // SAFETY: `data` holds the w x h UNSIGNED_BYTE image.
    unsafe { glTexSubImage2D(GL_TEXTURE_2D, level, x, y, w, h, format, GL_UNSIGNED_BYTE, ptr(data)) };
}

/// The whole storage of texture `name`.
fn storage(gl: &TestGl, name: GLuint) -> Vec<u8> {
    let m = gl.ctx().objs().textures[name as usize].mem;
    assert!(!m.impl_.is_null(), "texture {name} has no storage");
    gl.gpu_bytes(m.gpu, m.size)
}

/// `n` RGBA texels of 4 distinct bytes each: texel i = [4i+1, 4i+2, 4i+3, 4i+4].
fn ramp(n: usize) -> Vec<u8> {
    (0..n * 4).map(|i| (i + 1) as u8).collect()
}

/// Fill the (top-down, pair-pitched) default surface: storage texel
/// (col, row) = [10*col+1, 10*row+2, 0x55, 0x80+col].
fn fill_surface(gl: &TestGl, w: u32, h: u32) {
    let s = gl.ctx().default_surface;
    let pitch = tex_pitch(w) as usize;
    assert_eq!(s.size, pitch * h as usize * 4);
    /* rendered by the GPU: the CPU view is stale until invalidated */
    let mut px = gl.gpu_bytes(s.gpu, s.size);
    for row in 0..h as usize {
        for col in 0..w as usize {
            let o = (row * pitch + col) * 4;
            px[o..o + 4].copy_from_slice(&surf_texel(col as u32, row as u32));
        }
    }
    gl.gpu_render(s.gpu, &px);
}

/// `store` (rows of `pitch` texels) with the last texel of each row, the
/// pad texel of an odd width that no upload writes. New storage is
/// cleared, so it reads as zero.
fn pad_texels_unwritten<const N: usize>(mut store: [u8; N], pitch: usize) -> [u8; N] {
    for row in store.chunks_exact_mut(pitch * 4) {
        row[(pitch - 1) * 4..].fill(0);
    }
    store
}

fn surf_texel(col: u32, row: u32) -> [u8; 4] {
    [(10 * col + 1) as u8, (10 * row + 2) as u8, 0x55, (0x80 + col) as u8]
}

/// Backing for an "EGLImage": a descriptor over memory the test owns,
/// mapped for the GPU at 0x1234_0000.
fn external_mem(backing: &mut Vec<u8>) -> OsalGpuMem {
    external_mem_at(backing, 0x1234_0000)
}

fn external_mem_at(backing: &mut Vec<u8>, gpu: u64) -> OsalGpuMem {
    let cpu = backing.as_mut_ptr() as *mut c_void;
    crate::testutil::mock_map_phys(gpu, backing.len(), cpu);
    OsalGpuMem { cpu, gpu, phys: 0x1234_0000, size: backing.len(), impl_: cpu }
}

/// Does this build store GL_R8 / GL_RG8 narrow (`narrow_rg_class`)?
fn narrow_rg_here() -> bool {
    narrow_rg_class(GL_R8, GLES_TEXFMT_RGBA8, false) == GLES_TEXFMT_R8
}

/// A texture target this core does not have (GL_TEXTURE_2D_MULTISAMPLE, ES 3.1).
const BAD_TARGET: GLenum = 0x9100;

fn copy_tex_image(format: GLenum, x: GLint, y: GLint, w: GLsizei, h: GLsizei) {
    // SAFETY: plain GL call.
    unsafe { glCopyTexImage2D(GL_TEXTURE_2D, 0, format, x, y, w, h, 0) };
}

/// `n` blocks of `bb` bytes, block i filled with the byte i + 1.
fn blocks(n: usize, bb: usize) -> Vec<u8> {
    (0..n * bb).map(|i| (i / bb + 1) as u8).collect()
}

/// Level 0's blocks, every face: the storage holds the whole chain after them.
fn level0_blocks(gl: &TestGl, name: GLuint) -> Vec<u8> {
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let n = (t.block_w * t.block_h * t.block_bytes as u32 * t.layers as u32) as usize;
    storage(gl, name)[..n].to_vec()
}

fn compressed_image(format: GLenum, w: GLsizei, h: GLsizei, data: &[u8]) {
    // SAFETY: `data` holds imageSize bytes.
    unsafe { glCompressedTexImage2D(GL_TEXTURE_2D, 0, format, w, h, 0, data.len() as GLsizei, ptr(data)) };
}

fn bind_new(target: GLenum) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: valid out pointer, plain GL call.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

fn solid(n: usize, v: u8) -> Vec<u8> {
    vec![v; n * 4]
}

/// Holds the GC's choice for a test (`TEST_RGBA32F_OWN_CLASS`, and the
/// 128-bit float class in or out of the sampled mask) and puts it back.
/// The halves class is in the mask either way, as it is in the GC's
/// (the Mali's mask holds no class yet).
#[cfg(not(feature = "report-es2"))]
struct OwnClass;

/// `src`'s texels of `comps` components widened to four: the missing
/// channels read (0, 0, 1), the base-format rule (ES 3.0 3.8.3).
#[cfg(not(feature = "report-es2"))]
fn widened(src: &[f32], comps: usize) -> Vec<f32> {
    src.chunks(comps)
        .flat_map(|t| (0..4).map(|k| t.get(k).copied().unwrap_or_else(|| [0.0, 0.0, 1.0][k - 1])))
        .collect()
}

fn tex_mem(gl: &TestGl, name: GLuint) -> OsalGpuMem {
    gl.ctx().objs().textures[name as usize].mem
}

/// ETC1 `n` blocks, every byte `v`.
fn etc1(n: usize, v: u8) -> Vec<u8> {
    std::vec![v; n * 8]
}
#[cfg(not(feature = "report-es2"))]
impl OwnClass {
    fn set(own: bool, sampled: bool) -> OwnClass {
        use crate::backend::{gles_texfmt_bit, TEST_EXTRA_SAMPLED, TEST_HIDDEN_SAMPLED};
        use core::sync::atomic::Ordering::Relaxed;
        let bit = gles_texfmt_bit(GLES_TEXFMT_RGBA32F);
        let halves = gles_texfmt_bit(GLES_TEXFMT_RGBA16F);
        TEST_RGBA32F_OWN_CLASS.store(own, Relaxed);
        TEST_EXTRA_SAMPLED.store(if sampled { bit | halves } else { halves }, Relaxed);
        TEST_HIDDEN_SAMPLED.store(if sampled { 0 } else { bit }, Relaxed);
        OwnClass
    }
}
#[cfg(not(feature = "report-es2"))]
impl Drop for OwnClass {
    fn drop(&mut self) {
        use crate::backend::{TEST_EXTRA_SAMPLED, TEST_HIDDEN_SAMPLED};
        use core::sync::atomic::Ordering::Relaxed;
        TEST_RGBA32F_OWN_CLASS.store(false, Relaxed);
        TEST_EXTRA_SAMPLED.store(0, Relaxed);
        TEST_HIDDEN_SAMPLED.store(0, Relaxed);
    }
}
