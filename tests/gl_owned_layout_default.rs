// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! HOST-ONLY: the GL core's hooks that let a back end own a texture's texel
//! layout (`owned_layout`, `write_texels`, `read_texels`; src/gl/hooks.rs,
//! docs/notes/gc-tiled-storage.md section 3, issue #24) change nothing while
//! the back end owns no layout. The GC7000 owns its textures' layout by
//! default (src/vivante/owned.rs; tests/gc_tiled_storage_upload.rs checks
//! it), but only while the installed `g_backend` table is its own: its
//! hook compares the table's name pointer with `yakogl_backend_vivante`'s
//! (src/vivante/hooks.rs). A host test on a stand-in table, as here, keeps
//! the GL core's linear chain.
//!
//! Two things are checked on a GC7000 build, with this file's stand-in
//! table installed:
//!   - the build's hook (src/vivante/hooks.rs): `owned_layout` is `None`
//!     for every class the design note makes tiled-only (mipmapped cubes,
//!     2D arrays and 3D textures, 64-bit and 128-bit texels) and for a
//!     plain 2D texture, although owned storage is on;
//!   - the texels of each such class, uploaded through glTexImage2D,
//!     glTexSubImage2D, glTexImage3D, glTexStorage3D and glTexSubImage3D on a
//!     stand-in table with the GC7000's layout facts (layered textures
//!     walked by the texture unit, 64-byte levels), are in the GL core's
//!     linear stack: texel (x, y) of layer k of level l at
//!     `level_off[l] + ((k * h_l + y) * pitch_l + x) * bpp`, as before the
//!     hooks existed.
//!
//! No GPU runs (a heap of host memory, a back end table that records
//! nothing). Not in a `report-es2` build (no 3D textures, arrays or float
//! texels in ES 2.0).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_owned_layout_default
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::hooks;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::{glGetError, glPixelStorei};
use yakogl::gl::texture::{
    glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D, glTexImage3D, glTexStorage3D, glTexSubImage2D,
    glTexSubImage3D,
};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host (as tests/gl_mip_cpu_filter_pin.rs) ---------- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The GC7000's layout facts (`native_layered_textures`, 64-byte levels),
/// no job builder.
static GC_LAYOUT: YakoglBackend = YakoglBackend {
    name: c"gl-owned-layout-default".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 64,
    compressed_blocks_in_rows: false,
    native_layered_textures: true,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &GC_LAYOUT;
            assert!(!context::gl_context_create(8, 8).is_null());
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        });
    }
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn no_error(what: &str) {
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

/// The GL-core texture object behind `name`.
fn texture_object(name: GLuint) -> &'static context::GlTexture {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, name).expect("a texture name");
    c.texture_object(slot).expect("a texture object")
}

fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

/// Texel byte `i` of a texture's upload: a pattern no two places share
/// within a level, so a texel written to the wrong place is seen.
fn pattern(seed: u32, i: usize) -> u8 {
    (seed as usize * 131 + i * 7 + i / 251) as u8
}

/// The bytes of texel (x, y) of layer `k` of level `l` of `t` in the GL
/// core's linear stack.
fn linear_texel(t: &context::GlTexture, l: u32, k: u32, x: u32, y: u32) -> &'static [u8] {
    let bpp = t.bpp as usize;
    let lh = (t.height >> l).max(1);
    let pitch = t.level_pitch_at(l) as usize;
    let off = t.level_off[l as usize] as usize + (((k * lh + y) as usize) * pitch + x as usize) * bpp;
    assert!(off + bpp <= t.mem.size, "texel inside the storage");
    // SAFETY: inside the texture's host allocation (checked above).
    unsafe { core::slice::from_raw_parts((t.mem.cpu as *const u8).add(off), bpp) }
}

/// Every texel of layer `k`, level `l` of `t` is `src` (w x h tightly packed
/// texels of the storage's own bytes) at (x0, y0).
fn assert_rect(t: &context::GlTexture, l: u32, k: u32, (x0, y0, w, h): (u32, u32, u32, u32), src: &[u8], what: &str) {
    let bpp = t.bpp as usize;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) as usize) * bpp;
            assert_eq!(
                linear_texel(t, l, k, x0 + x, y0 + y),
                &src[i..i + bpp],
                "{what}: level {l} layer {k} texel ({}, {})",
                x0 + x,
                y0 + y
            );
        }
    }
}

fn texels(seed: u32, w: u32, h: u32, d: u32, bpp: u32) -> Vec<u8> {
    (0..(w * h * d * bpp) as usize).map(|i| pattern(seed, i)).collect()
}

/// The GC7000's hook owns no layout under a stand-in table: `None` for
/// every class the design note makes tiled-only, and for a plain 2D
/// texture, with owned storage on (its default).
#[test]
fn under_a_stand_in_table_the_gc7000_hook_owns_no_layout() {
    let _g = context();
    assert!(yakogl::vivante::owned::enabled(), "owned storage is on by default");
    let cases: [(backend::GlesTexType, u8, u32, u32, u32, u8); 7] = [
        (backend::GLES_TEXTYPE_CUBE, backend::GLES_TEXFMT_RGBA8, 256, 256, 6, 9),
        (backend::GLES_TEXTYPE_CUBE, backend::GLES_TEXFMT_RGBA32UI, 256, 256, 6, 9),
        (backend::GLES_TEXTYPE_2D_ARRAY, backend::GLES_TEXFMT_RGBA8, 64, 64, 4, 7),
        (backend::GLES_TEXTYPE_3D, backend::GLES_TEXFMT_RGBA8, 32, 32, 32, 6),
        (backend::GLES_TEXTYPE_2D, backend::GLES_TEXFMT_RGBA16F, 64, 64, 1, 1),
        (backend::GLES_TEXTYPE_2D, backend::GLES_TEXFMT_RGBA32F, 16, 16, 1, 5),
        (backend::GLES_TEXTYPE_2D, backend::GLES_TEXFMT_RGBA8, 256, 256, 1, 1),
    ];
    for (ty, fmt, w, h, layers, levels) in cases {
        assert_eq!(hooks::owned_layout(ty, fmt, w, h, layers, levels), None, "type {ty} fmt {fmt} {w}x{h}x{layers}");
    }
}

/// A mipmapped cube, every face of every level uploaded with glTexImage2D
/// and one face's level rewritten in part with glTexSubImage2D: each face is
/// its rows of the linear stack.
#[test]
fn a_mipmapped_cube_stays_linear() {
    let _g = context();
    let tex = new_texture(GL_TEXTURE_CUBE_MAP);
    let size = 16u32;
    let levels = 5u32;
    let mut images = Vec::new();
    for l in 0..levels {
        let s = (size >> l).max(1);
        for f in 0..6u32 {
            let data = texels(l * 6 + f, s, s, 1, 4);
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                    l as GLint,
                    GL_RGBA8 as GLint,
                    s as GLsizei,
                    s as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    data.as_ptr() as *const c_void,
                );
            }
            no_error("glTexImage2D of a cube face");
            images.push(data);
        }
    }
    let sub = texels(99, 3, 2, 1, 4);
    unsafe {
        glTexSubImage2D(
            GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
            1,
            2,
            5,
            3,
            2,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            sub.as_ptr() as *const c_void,
        );
    }
    no_error("glTexSubImage2D of a cube face");
    let t = texture_object(tex);
    for l in 0..levels {
        let s = (size >> l).max(1);
        for f in 0..6u32 {
            let mut want = images[(l * 6 + f) as usize].clone();
            if l == 1 && f == 3 {
                for y in 0..2u32 {
                    for x in 0..3u32 {
                        let d = (((5 + y) * s + 2 + x) * 4) as usize;
                        let i = ((y * 3 + x) * 4) as usize;
                        want[d..d + 4].copy_from_slice(&sub[i..i + 4]);
                    }
                }
            }
            assert_rect(t, l, f, (0, 0, s, s), &want, "cube");
        }
    }
    unsafe { glDeleteTextures(1, &tex) };
}

/// A mipmapped 3D texture of glTexImage3D, one level rewritten in part with
/// glTexSubImage3D across two slices: slice `z` of level `l` is layer `z`
/// of the level's linear stack.
#[test]
fn a_mipmapped_3d_texture_stays_linear() {
    let _g = context();
    let tex = new_texture(GL_TEXTURE_3D);
    let (w, h, d) = (8u32, 8u32, 4u32);
    let mut images = Vec::new();
    for l in 0..4u32 {
        let (lw, lh, ld) = ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1));
        let data = texels(40 + l, lw, lh, ld, 4);
        unsafe {
            glTexImage3D(
                GL_TEXTURE_3D,
                l as GLint,
                GL_RGBA8 as GLint,
                lw as GLsizei,
                lh as GLsizei,
                ld as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                data.as_ptr() as *const c_void,
            );
        }
        no_error("glTexImage3D");
        images.push(data);
    }
    let sub = texels(77, 2, 3, 2, 4);
    unsafe {
        glTexSubImage3D(GL_TEXTURE_3D, 0, 1, 2, 1, 2, 3, 2, GL_RGBA, GL_UNSIGNED_BYTE, sub.as_ptr() as *const c_void);
    }
    no_error("glTexSubImage3D");
    let t = texture_object(tex);
    for l in 0..4u32 {
        let (lw, lh, ld) = ((w >> l).max(1), (h >> l).max(1), (d >> l).max(1));
        let slice = (lw * lh * 4) as usize;
        for z in 0..ld {
            let mut want = images[l as usize][z as usize * slice..(z as usize + 1) * slice].to_vec();
            if l == 0 && (1..3).contains(&z) {
                for y in 0..3u32 {
                    for x in 0..2u32 {
                        let dst = (((2 + y) * lw + 1 + x) * 4) as usize;
                        let i = ((((z - 1) * 3 + y) * 2 + x) * 4) as usize;
                        want[dst..dst + 4].copy_from_slice(&sub[i..i + 4]);
                    }
                }
            }
            assert_rect(t, l, z, (0, 0, lw, lh), &want, "3D");
        }
    }
    unsafe { glDeleteTextures(1, &tex) };
}

/// An immutable mipmapped 2D array of 64-bit texels (RGBA16F, the twin's
/// wide class) from glTexStorage3D, each layer of two levels written with
/// glTexSubImage3D: every layer is its rows of the linear stack, the half
/// floats stored as given.
#[test]
fn a_wide_2d_array_stays_linear() {
    let _g = context();
    let tex = new_texture(GL_TEXTURE_2D_ARRAY);
    let (w, h, layers) = (8u32, 4u32, 3u32);
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 2, GL_RGBA16F, w as GLsizei, h as GLsizei, layers as GLsizei) };
    no_error("glTexStorage3D");
    /* normal finite halves (exponent 1 ..= 15), which the store keeps
     * exactly */
    let half = |seed: u32, w: u32, h: u32| -> Vec<u8> {
        let mut v = texels(seed, w, h, layers, 8);
        for p in v.chunks_mut(2) {
            p[1] = (p[1] & 0x3b) | 0x04;
        }
        v
    };
    let mut images = Vec::new();
    for l in 0..2u32 {
        let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
        let data = half(60 + l, lw, lh);
        unsafe {
            glTexSubImage3D(
                GL_TEXTURE_2D_ARRAY,
                l as GLint,
                0,
                0,
                0,
                lw as GLsizei,
                lh as GLsizei,
                layers as GLsizei,
                GL_RGBA,
                GL_HALF_FLOAT,
                data.as_ptr() as *const c_void,
            );
        }
        no_error("glTexSubImage3D of a 2D array");
        images.push(data);
    }
    let t = texture_object(tex);
    assert_eq!(t.bpp, 8, "RGBA16F storage");
    for l in 0..2u32 {
        let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
        let slice = (lw * lh * 8) as usize;
        for k in 0..layers {
            let want = &images[l as usize][k as usize * slice..(k as usize + 1) * slice];
            assert_rect(t, l, k, (0, 0, lw, lh), want, "2D array");
        }
    }
    unsafe { glDeleteTextures(1, &tex) };
}
