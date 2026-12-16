// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): glInvalidateSubFramebuffer on an attached R or RG
//! integer texture (gap G2 of docs/notes/v3d-format-matrix.md, plan #383). The
//! twelve formats (R8I .. RG32UI) are drawn as their store's wide surface.
//!
//! Held, each looping over the twelve formats:
//!
//! 1. attachment 0 of a 2D texture: a sub-invalidate of a rectangle inside it
//!    is GL_NO_ERROR, the framebuffer stays complete, and a later clear and
//!    read-back of the whole surface gives the cleared value with the absent
//!    channels 0, 0, 1;
//! 2. a 2D-array layer and a level 1 attachment: a rectangle inside the
//!    level's size and one crossing its edge are both GL_NO_ERROR;
//! 3. a negative width or height is GL_INVALID_VALUE. This is what the GL core
//!    returns (ES 3.0 4.5.2 says so for negative sizes); the V3D adds nothing.
//!
//! Invalidation is a hint: no later clear or read-back changes. What it cannot
//! see: the GPU. The back end is a stand-in; nothing here is verified on
//! hardware.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_v3d_int_rg_invalidate_sub
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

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

/// The stand-in: a clear of an integer target stores the low bits of the four
/// raw values in the target's layout, little endian, rows tightly packed (the
/// GL core reads back what it was told).
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let t = &d.targets[0];
    let Some(l) = backend::gles_surf_int_layout(t.format) else { return 0 };
    if !d.do_clear || t.gpu == 0 {
        return 0;
    }
    let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
    let v = d.clear_rgba.map(f32::to_bits);
    let step = l.bits as usize / 8;
    let mut px = vec![0u8; bpp];
    for ch in 0..l.channels as usize {
        px[ch * step..ch * step + step].copy_from_slice(&v[ch].to_le_bytes()[..step]);
    }
    let base = t.gpu as *mut u8;
    for y in 0..t.h as usize {
        for x in 0..t.w as usize {
            core::ptr::copy_nonoverlapping(px.as_ptr(), base.add((y * t.w as usize + x) * bpp), bpp);
        }
    }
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-v3d-int-rg-invalidate-sub".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glColorMask(1, 1, 1, 1);
        glDisable(GL_BLEND);
        glFinish();
    }
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/* ---- the twelve formats -------------------------------------------------- */

/// One of the twelve R and RG integer formats.
#[derive(Clone, Copy)]
struct Row {
    name: &'static str,
    ifmt: GLenum,
    channels: u8,
    signed: bool,
}

const fn row(name: &'static str, ifmt: GLenum, channels: u8, signed: bool) -> Row {
    Row { name, ifmt, channels, signed }
}

const ROWS: [Row; 12] = [
    row("R8I", GL_R8I, 1, true),
    row("R8UI", GL_R8UI, 1, false),
    row("RG8I", GL_RG8I, 2, true),
    row("RG8UI", GL_RG8UI, 2, false),
    row("R16I", GL_R16I, 1, true),
    row("R16UI", GL_R16UI, 1, false),
    row("RG16I", GL_RG16I, 2, true),
    row("RG16UI", GL_RG16UI, 2, false),
    row("R32I", GL_R32I, 1, true),
    row("R32UI", GL_R32UI, 1, false),
    row("RG32I", GL_RG32I, 2, true),
    row("RG32UI", GL_RG32UI, 2, false),
];

/// Where the format is attached.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture2d,
    ArrayLayer,
    Level1,
}

/// A bound framebuffer with the format at attachment 0; dropped, it unbinds
/// and deletes it. `w` is the attached level's width.
struct Fbo {
    fb: GLuint,
    tex: GLuint,
    w: GLsizei,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(1, &self.tex);
        }
    }
}

fn fbo(r: &Row, kind: Kind) -> Fbo {
    let (mut fb, mut tex) = (0, 0);
    let mut w = 8;
    // SAFETY: room for one name each; the layer and level named are there.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenTextures(1, &mut tex);
        match kind {
            Kind::Texture2d | Kind::Level1 => {
                let level = if matches!(kind, Kind::Level1) { 1 } else { 0 };
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, 3, r.ifmt, 8, 8);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
                w >>= level;
            }
            Kind::ArrayLayer => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, r.ifmt, 8, 8, 3);
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, 1);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: storage and attach", r.name);
    Fbo { fb, tex, w }
}

/// glClearBufferiv/uiv of draw buffer 0 with `v`.
fn clear(r: &Row, v: [GLint; 4]) {
    // SAFETY: four values.
    unsafe {
        if r.signed {
            glClearBufferiv(GL_COLOR, 0, v.as_ptr());
        } else {
            glClearBufferuiv(GL_COLOR, 0, v.as_ptr() as *const GLuint);
        }
    }
}

/// The read-back of a clear of `v`: the format's channels, then 0, 0, 1.
fn expected(r: &Row, v: [GLint; 4]) -> [u32; 4] {
    let g = if r.channels == 2 { v[1] as u32 } else { 0 };
    [v[0] as u32, g, 0, 1]
}

/// glReadPixels of the `w` x `w` attachment as GL_RGBA_INTEGER: every pixel
/// must be `want`.
fn read_back(r: &Row, w: GLsizei, want: [u32; 4], what: &str) {
    let mut px = vec![0u32; (w * w * 4) as usize];
    // SAFETY: room for w x w pixels of four 32-bit values.
    unsafe {
        glReadPixels(
            0,
            0,
            w,
            w,
            GL_RGBA_INTEGER,
            if r.signed { GL_INT } else { GL_UNSIGNED_INT },
            px.as_mut_ptr() as *mut c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {what}: read back", r.name);
    for (n, p) in px.chunks(4).enumerate() {
        assert_eq!(p, want, "{} {what}: pixel {n}", r.name);
    }
}

/// glInvalidateSubFramebuffer of colour attachment 0; the GL error it left.
fn invalidate_sub(x: GLint, y: GLint, w: GLsizei, h: GLsizei) -> GLenum {
    let at = [GL_COLOR_ATTACHMENT0];
    // SAFETY: one attachment listed.
    unsafe { glInvalidateSubFramebuffer(GL_FRAMEBUFFER, 1, at.as_ptr(), x, y, w, h) };
    err()
}

#[test]
fn texture_2d_attachment_0_sub_invalidate_keeps_clears_and_read_back() {
    let _g = context();
    for r in &ROWS {
        let f = fbo(r, Kind::Texture2d);
        clear(r, [5, 6, 7, 8]);
        assert_eq!(invalidate_sub(2, 2, 4, 4), GL_NO_ERROR, "{}: inside", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}: still complete", r.name);
        let v = [9, 10, 11, 12];
        clear(r, v);
        read_back(r, f.w, expected(r, v), "clear after the sub-invalidate");
        assert_eq!(err(), GL_NO_ERROR, "{}", r.name);
    }
}

#[test]
fn array_layer_and_level_1_sub_invalidate_inside_and_across_the_edge_is_no_error() {
    let _g = context();
    for r in &ROWS {
        for kind in [Kind::ArrayLayer, Kind::Level1] {
            let f = fbo(r, kind);
            clear(r, [5, 6, 7, 8]);
            // the level is 8 wide (layer) or 4 wide (level 1)
            assert_eq!(invalidate_sub(1, 1, f.w - 2, f.w - 2), GL_NO_ERROR, "{} {kind:?}: inside", r.name);
            assert_eq!(invalidate_sub(f.w - 2, f.w - 2, 4, 4), GL_NO_ERROR, "{} {kind:?}: across the edge", r.name);
            assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {kind:?}: still complete", r.name);
            let v = [1, 2, 3, 4];
            clear(r, v);
            read_back(r, f.w, expected(r, v), &format!("{kind:?} clear after"));
        }
    }
}

/// The GL core: a negative width or height is GL_INVALID_VALUE (ES 3.0
/// 4.5.2); pinned as it answers.
#[test]
fn negative_width_or_height_is_invalid_value() {
    let _g = context();
    for r in &ROWS {
        let _f = fbo(r, Kind::Texture2d);
        assert_eq!(invalidate_sub(0, 0, -1, 4), GL_INVALID_VALUE, "{}: width", r.name);
        assert_eq!(invalidate_sub(0, 0, 4, -1), GL_INVALID_VALUE, "{}: height", r.name);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{}", r.name);
    }
}
