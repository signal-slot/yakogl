// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGenerateMipmap refuses GL_RGBA32F also where the back end stores it as
//! half floats (ES 3.0.6 3.8.10.5; issue #24): the format is not
//! texture-filterable, whatever class holds its texels.
//!
//! The Mali of arch 10 (`gpu::mali::SAMPLED_TEXFMTS`) does not list the
//! 128-bit float class, so the GL core holds the name as RGBA16F there
//! (`rgba32f_own_class` in src/gl/texture.rs). glGenerateMipmap took it and
//! filtered the halves. It is GL_INVALID_OPERATION and the levels stay as
//! they were, for an image of glTexImage2D and of glTexStorage2D. RGBA16F, in
//! the same class, keeps its chain.
//!
//! The Mali back end's table runs on a stand-in OSAL with no hardware; the
//! levels are read from the texture's own memory.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test es3_mipmap_rgba32f
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, GLES_TEXFMT_RGBA16F};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::mali::backend::yakogl_backend_mali;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host (as tests/mali_npot_mip_gl.rs) --------------- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: p, gpu: p as u64, phys: p as u64, size, impl_: p } };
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

/// The Mali's table with the entries that need hardware stood in.
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: c"es3-mipmap-rgba32f".as_ptr() as *const c_char,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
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
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
        max_index_size: 0,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn lock() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are static or leaked; the lock serialises.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            assert!(!context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- the chains --------------------------------------------------------- */

/// Halves per level of the 4x4 RGBA chain.
const LEVELS: [usize; 3] = [64, 16, 4];
const ONE: u16 = 0x3c00;

/// The halves of `level` of texture `tex`, read from its memory.
fn level_of(tex: GLuint, level: usize) -> Vec<u16> {
    let c = context::current().expect("a context");
    let t = &c.objs_ref().textures[tex as usize];
    assert_eq!((t.texfmt, t.bpp), (GLES_TEXFMT_RGBA16F, 8), "held as halves");
    let at = t.level_off[level] as usize;
    let width = (4usize >> level).max(1);
    let (row, pitch) = (width * 8, t.level_pitch_at(level as u32) as usize * 8);
    // SAFETY: the texture owns its live allocation and nothing writes it here.
    let bytes = unsafe { core::slice::from_raw_parts(t.mem.cpu.cast::<u8>(), t.mem.size) };
    (0..width)
        .flat_map(|y| bytes[at + y * pitch..at + y * pitch + row].as_chunks::<2>().0)
        .map(|&b| u16::from_le_bytes(b))
        .collect()
}

/// A 4x4 texture of `internal` whose three levels the caller wrote: level 0
/// all ones, levels 1 and 2 all zeros.
fn written_chain(internal: GLenum, storage: bool) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        if storage {
            glTexStorage2D(GL_TEXTURE_2D, 3, internal, 4, 4);
        }
        for (l, &halves) in LEVELS.iter().enumerate() {
            let side = 4 >> l;
            let texels = vec![if l == 0 { 1.0f32 } else { 0.0 }; halves];
            let px = texels.as_ptr().cast::<c_void>();
            if storage {
                glTexSubImage2D(GL_TEXTURE_2D, l as GLint, 0, 0, side, side, GL_RGBA, GL_FLOAT, px);
            } else {
                let internal = internal as GLint;
                glTexImage2D(GL_TEXTURE_2D, l as GLint, internal, side, side, 0, GL_RGBA, GL_FLOAT, px);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "the three levels");
    tex
}

fn chain(tex: GLuint) -> Vec<Vec<u16>> {
    (0..LEVELS.len()).map(|l| level_of(tex, l)).collect()
}

#[test]
fn rgba32f_held_as_halves_is_refused_and_its_levels_stay() {
    let _g = lock();
    let want: Vec<Vec<u16>> = LEVELS.iter().enumerate().map(|(l, &n)| vec![if l == 0 { ONE } else { 0 }; n]).collect();
    for storage in [false, true] {
        let tex = written_chain(GL_RGBA32F, storage);
        assert_eq!(chain(tex), want, "storage {storage}: before");
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(err(), GL_INVALID_OPERATION, "storage {storage}");
        assert_eq!(chain(tex), want, "storage {storage}: after");
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
}

#[test]
fn rgba16f_keeps_its_chain() {
    let _g = lock();
    for storage in [false, true] {
        let tex = written_chain(GL_RGBA16F, storage);
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(err(), GL_NO_ERROR, "storage {storage}");
        let want: Vec<Vec<u16>> = LEVELS.iter().map(|&n| vec![ONE; n]).collect();
        assert_eq!(chain(tex), want, "storage {storage}");
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
}
