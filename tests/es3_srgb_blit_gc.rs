// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000UL's `fbo.blit.conversion.srgb8_alpha8_to_*` rows of
//! dEQP-GLES3 on the host (family `gc-srgb-target`,
//! tools/cts/x2-gles3-families/gc-srgb-target.txt; issue #24; ES 3.0.6
//! 4.3.3; docs/es3/srgb.md 3.2).
//!
//! An `SRGB8_ALPHA8` renderbuffer the pixel engine rendered (A8R8G8B8, so
//! B,G,R,A in memory, as `YakoglBackend::rt_rgba8888_is_bgra` says of the
//! GC7000) is blitted 1:1 NEAREST into a renderbuffer of each destination
//! format of those rows that the GC7000UL renders: R8, RG8, RGB8, RGBA8,
//! RGB565, RGBA4, RGB5_A1, RGB10_A2, R16F, RG16F, RGBA16F and
//! SRGB8_ALPHA8 (R32F, RG32F, RGBA32F and R11F_G11F_B10F are NotSupported
//! on the X2: no GL_EXT_color_buffer_float). The source's red, green and
//! blue must arrive decoded to linear, alpha a linear byte, then quantised
//! to the destination's bits; the channels the destination lacks read 0, 0,
//! 0, 1; sRGB to sRGB keeps the bytes. Every value read back is checked
//! against the ES 3.0 formulas computed here in f64, within one step of the
//! destination's bits (dEQP's own threshold for these rows is wider).
//! `tests/gc_srgb_target.rs` holds the RGBA8 rows and the texture sides;
//! this file holds the other destinations, the half floats and the packed
//! formats, whose stores and reads differ from RGBA8's.
//!
//! No GPU runs: the stand-in back end has the GC7000's channel order and
//! stores a clear as its pixel engine does (the colour clamped, red, green
//! and blue encoded for the sRGB surface, in B,G,R,A). The source gets one
//! colour a column by scissored clears, so a channel swap or a column
//! mix-up shows.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_srgb_blit_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the ES 3.0 formulas (docs/es3/srgb.md appendix), in f64 ------------- */

/// 8-bit sRGB to linear (ES 3.0.6 3.8.16).
fn decode(i: u8) -> f64 {
    let c = i as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear to 8-bit sRGB (ES 3.0.6 4.1.8): clamped, the nearest byte.
fn encode(l: f64) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let s = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5).floor() as u8
}

/// A linear value as an unsigned normalised byte.
fn unorm(l: f64) -> u8 {
    (l.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

/* ---- a context on the host with the GC7000's channel order --------------- */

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

/// A clear as the GC7000's pixel engine stores it into an RGBA8888 or an
/// sRGB surface (both A8R8G8B8): the colour clamped to [0, 1], red, green
/// and blue encoded for the sRGB surface, the bytes B,G,R,A. The row pitch
/// is the width (every image here is 4 wide); a scissor keeps the clear to
/// its columns. Other targets are left alone.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if !d.do_clear {
        return 0;
    }
    let n = (d.num_targets as usize).max(1);
    for i in 0..n {
        let (gpu, w, h, format) = if d.num_targets == 0 {
            (d.target_gpu, d.target_w, d.target_h, d.target_format)
        } else {
            let t = &d.targets[i];
            (t.gpu, t.w, t.h, t.format)
        };
        if gpu == 0 || (d.clear_target_mask != 0 && d.clear_target_mask & (1 << i) == 0) {
            continue;
        }
        let srgb = backend::gles_surf_is_srgb(format);
        if !srgb && format != backend::GLES_SURF_RGBA8888 {
            continue;
        }
        let c = d.clear_rgba.map(|v| v as f64);
        let ch = |k: usize| if srgb { encode(c[k]) } else { unorm(c[k]) };
        let px = [ch(2), ch(1), ch(0), unorm(c[3])];
        /* the scissor's columns (the tests scissor whole columns only) */
        let (x0, x1) = if d.scissor {
            (d.scissor_rect[0].max(0) as u32, (d.scissor_rect[0] + d.scissor_rect[2]).max(0) as u32)
        } else {
            (0, w)
        };
        let base = gpu as *mut u8;
        for y in 0..h {
            for x in x0..x1.min(w) {
                core::ptr::copy_nonoverlapping(px.as_ptr(), base.add(((y * w + x) * 4) as usize), 4);
            }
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

/// The GC7000's answer where it matters here: its RGBA8888 (and so sRGB)
/// target is B,G,R,A.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-srgb-blit-gc".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: true,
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
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const W: GLsizei = 4;
const H: GLsizei = 2;

/// A framebuffer, bound to both targets, with a `format` renderbuffer of
/// W x H on colour attachment 0.
fn rb_fbo(format: GLenum) -> GLuint {
    let (mut rb, mut fb) = (0, 0);
    // SAFETY: room for one name each.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, W, H);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{format:#x} renderbuffer");
    }
    assert_eq!(err(), GL_NO_ERROR, "{format:#x} renderbuffer");
    fb
}

/// One linear colour a column, of distinct channels (a red/blue swap or a
/// column mix-up shows), dark and bright ends of the curve both used.
const COLUMNS: [[f32; 4]; W as usize] =
    [[0.8, 0.4, 0.1, 0.6], [0.02, 0.5, 0.95, 1.0], [0.0, 0.003, 0.25, 0.2], [1.0, 0.7, 0.001, 0.0]];

/// The source: an sRGB renderbuffer whose columns the pixel engine cleared
/// to `COLUMNS`.
fn source() -> GLuint {
    let fb = rb_fbo(GL_SRGB8_ALPHA8);
    // SAFETY: plain GL calls on the framebuffer just made.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        for (x, c) in COLUMNS.iter().enumerate() {
            glScissor(x as GLint, 0, 1, H);
            glClearColor(c[0], c[1], c[2], c[3]);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        glDisable(GL_SCISSOR_TEST);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    fb
}

/// The source's stored bytes in column `x`, R,G,B,A (alpha linear).
fn stored(x: usize) -> [u8; 4] {
    let c = COLUMNS[x].map(|v| v as f64);
    [encode(c[0]), encode(c[1]), encode(c[2]), unorm(c[3])]
}

/// What the blit carries out of column `x`: red, green and blue decoded,
/// alpha the byte as a linear value.
fn linear(x: usize) -> [f64; 4] {
    let s = stored(x);
    [decode(s[0]), decode(s[1]), decode(s[2]), s[3] as f64 / 255.0]
}

fn blit(src: GLuint, dst: GLuint) {
    // SAFETY: plain GL calls on framebuffers this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// Every pixel of `fb` as glReadPixels(RGBA, UNSIGNED_BYTE) gives it.
fn read_bytes(fb: GLuint) -> Vec<[u8; 4]> {
    let mut px = vec![0x77u8; (W * H * 4) as usize];
    // SAFETY: room for W x H RGBA pixels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
}

/// Every pixel of `fb` as glReadPixels(RGBA, FLOAT) gives it.
fn read_floats(fb: GLuint) -> Vec<[f32; 4]> {
    let mut px = vec![-7.0f32; (W * H * 4) as usize];
    // SAFETY: room for W x H RGBA float pixels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_FLOAT, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
}

/// A linear value at `bits` unorm bits, as glReadPixels(UNSIGNED_BYTE)
/// widens it back to a byte; a channel the format lacks reads 0 (1 for
/// alpha).
fn unorm_at(l: f64, bits: u32, ch: usize) -> u8 {
    if bits == 0 {
        return if ch == 3 { 255 } else { 0 };
    }
    let max = ((1u32 << bits) - 1) as f64;
    let q = (l.clamp(0.0, 1.0) * max + 0.5).floor();
    unorm(q / max)
}

/// One step of `bits` bits, in bytes (at least one byte: the rounding of
/// the widening back to eight bits).
fn step(bits: u32) -> i32 {
    if bits == 0 {
        0
    } else {
        (255 / ((1u32 << bits) - 1)).max(1) as i32
    }
}

/// sRGB into each fixed-point destination: decoded, quantised to the
/// destination's bits; its missing channels 0, 0, 0, 1. dEQP
/// fbo.blit.conversion.srgb8_alpha8_to_{r8,rg8,rgb8,rgba8,rgb565,rgba4,
/// rgb5_a1,rgb10_a2}.
#[test]
fn srgb_into_fixed_point_destinations_decodes() {
    let _g = context();
    let s = source();
    for (format, bits) in [
        (GL_R8, [8, 0, 0, 0]),
        (GL_RG8, [8, 8, 0, 0]),
        (GL_RGB8, [8, 8, 8, 0]),
        (GL_RGBA8, [8, 8, 8, 8]),
        (GL_RGB565, [5, 6, 5, 0]),
        (GL_RGBA4, [4, 4, 4, 4]),
        (GL_RGB5_A1, [5, 5, 5, 1]),
        (GL_RGB10_A2, [10, 10, 10, 2]),
    ] {
        let d = rb_fbo(format);
        blit(s, d);
        for (i, p) in read_bytes(d).iter().enumerate() {
            let x = i % W as usize;
            let l = linear(x);
            for ch in 0..4 {
                let want = unorm_at(l[ch], bits[ch], ch);
                /* RGB10_A2 widens to a byte in one rounding: its step is
                 * below a byte, the tolerance one byte */
                let tol = step(bits[ch].min(8));
                assert!(
                    (p[ch] as i32 - want as i32).abs() <= tol,
                    "{format:#x} pixel {i} channel {ch}: got {}, want {want} (linear {:.5}, stored {:?})",
                    p[ch],
                    l[ch],
                    stored(x)
                );
            }
        }
    }
}

/// sRGB into each half-float destination: decoded to linear; the channels
/// it lacks 0, 0, 0, 1. dEQP fbo.blit.conversion.srgb8_alpha8_to_{r16f,
/// rg16f,rgba16f}.
#[test]
fn srgb_into_half_float_destinations_decodes() {
    let _g = context();
    let s = source();
    for (format, n) in [(GL_R16F, 1usize), (GL_RG16F, 2), (GL_RGBA16F, 4)] {
        let d = rb_fbo(format);
        blit(s, d);
        for (i, p) in read_floats(d).iter().enumerate() {
            let l = linear(i % W as usize);
            for ch in 0..4 {
                let want = if ch < n {
                    l[ch]
                } else if ch == 3 {
                    1.0
                } else {
                    0.0
                };
                /* a half float's ten mantissa bits: under 2^-11 relative */
                assert!(
                    (p[ch] as f64 - want).abs() <= want.abs() / 1024.0 + 1e-6,
                    "{format:#x} pixel {i} channel {ch}: got {}, want {want:.6}",
                    p[ch]
                );
            }
        }
    }
}

/// sRGB into sRGB: the bytes, R,G,B,A as the source holds them. dEQP
/// fbo.blit.conversion.srgb8_alpha8_to_srgb8_alpha8.
#[test]
fn srgb_into_srgb_keeps_the_bytes() {
    let _g = context();
    let s = source();
    let d = rb_fbo(GL_SRGB8_ALPHA8);
    blit(s, d);
    for (i, p) in read_bytes(d).iter().enumerate() {
        assert_eq!(*p, stored(i % W as usize), "pixel {i}");
    }
}

/// The source itself reads back as the stored bytes in R,G,B,A: the
/// stand-in and the GL core agree on the PE's order before anything is
/// blitted (a failure here is the harness's, not the blit's).
#[test]
fn the_source_reads_back_its_stored_bytes() {
    let _g = context();
    let s = source();
    for (i, p) in read_bytes(s).iter().enumerate() {
        assert_eq!(*p, stored(i % W as usize), "pixel {i}");
    }
}
