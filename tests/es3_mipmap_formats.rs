// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which formats glGenerateMipmap takes (ES 3.0.6 3.8.10.5; issue #24): the
//! base level has an unsized format, or a sized one that is both
//! colour-renderable and texture-filterable; anything else is
//! GL_INVALID_OPERATION.
//!
//! Every format of ES 3.0 (the unsized pairs, the sized colour and depth
//! formats of tables 3.2 and 3.13, ETC2 and EAC) is specified by
//! glTexImage2D / glCompressedTexImage2D and by glTexStorage2D, and asked for
//! its chain. This build lists GL_EXT_color_buffer_half_float, which makes
//! R16F, RG16F, RGB16F and RGBA16F renderable, and not
//! GL_EXT_color_buffer_float. The RGB16F chain is then read back: its texels
//! are the box filter of the level before, values outside 0 to 1 included.
//!
//! The GC7000UL back end runs on a stand-in OSAL and the CPU filters every
//! chain read here; nothing is measured on a board.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_mipmap_formats
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host (as tests/es3_copytex_int.rs) ---------------- */

static NEXT_GPU: AtomicU64 = AtomicU64::new(0x1000);
static FENCE: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    let gpu = heap + NEXT_GPU.fetch_add((size as u64).next_multiple_of(4096), Ordering::Relaxed);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: p, gpu, phys: gpu, size, impl_: p } };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: a live descriptor; a freed one is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCE.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCE.load(Ordering::Relaxed)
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
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
            assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            assert!(!yakogl::gl::context::gl_context_create(16, 16).is_null());
        });
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- the formats -------------------------------------------------------- */

/// A format of glTexImage2D: internal format, format, type, and whether
/// glGenerateMipmap takes it.
type Row = (&'static str, GLenum, GLenum, GLenum, bool);

macro_rules! row {
    ($i:ident, $f:ident, $t:ident, $ok:literal) => {
        (concat!(stringify!($i), " ", stringify!($t)), $i, $f, $t, $ok)
    };
}

/// ES 3.0.6 table 3.3 (and GL_EXT_texture_format_BGRA8888's): every unsized
/// format has a chain.
const UNSIZED: &[Row] = &[
    row!(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, true),
    row!(GL_RGBA, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, true),
    row!(GL_RGBA, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, true),
    row!(GL_RGB, GL_RGB, GL_UNSIGNED_BYTE, true),
    row!(GL_RGB, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, true),
    row!(GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, true),
    row!(GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE, true),
    row!(GL_ALPHA, GL_ALPHA, GL_UNSIGNED_BYTE, true),
    row!(GL_BGRA_EXT, GL_BGRA_EXT, GL_UNSIGNED_BYTE, true),
];

/// ES 3.0.6 table 3.2's sized formats.
const SIZED: &[Row] = &[
    row!(GL_R8, GL_RED, GL_UNSIGNED_BYTE, true),
    row!(GL_RG8, GL_RG, GL_UNSIGNED_BYTE, true),
    row!(GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, true),
    row!(GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, true),
    row!(GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, true),
    row!(GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, true),
    row!(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, true),
    row!(GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, true),
    row!(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, true),
    row!(GL_R16F, GL_RED, GL_HALF_FLOAT, true),
    row!(GL_RG16F, GL_RG, GL_HALF_FLOAT, true),
    row!(GL_RGB16F, GL_RGB, GL_HALF_FLOAT, true),
    row!(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, true),
    /* not colour-renderable */
    row!(GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE, false),
    row!(GL_R8_SNORM, GL_RED, GL_BYTE, false),
    row!(GL_RG8_SNORM, GL_RG, GL_BYTE, false),
    row!(GL_RGB8_SNORM, GL_RGB, GL_BYTE, false),
    row!(GL_RGBA8_SNORM, GL_RGBA, GL_BYTE, false),
    row!(GL_RGB9_E5, GL_RGB, GL_HALF_FLOAT, false),
    row!(GL_R11F_G11F_B10F, GL_RGB, GL_HALF_FLOAT, false),
    /* not filterable */
    row!(GL_R32F, GL_RED, GL_FLOAT, false),
    row!(GL_RG32F, GL_RG, GL_FLOAT, false),
    row!(GL_RGB32F, GL_RGB, GL_FLOAT, false),
    row!(GL_RGBA32F, GL_RGBA, GL_FLOAT, false),
    row!(GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV, false),
    row!(GL_R8I, GL_RED_INTEGER, GL_BYTE, false),
    row!(GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, false),
    row!(GL_R16I, GL_RED_INTEGER, GL_SHORT, false),
    row!(GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, false),
    row!(GL_R32I, GL_RED_INTEGER, GL_INT, false),
    row!(GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, false),
    row!(GL_RG8I, GL_RG_INTEGER, GL_BYTE, false),
    row!(GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, false),
    row!(GL_RG16I, GL_RG_INTEGER, GL_SHORT, false),
    row!(GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, false),
    row!(GL_RG32I, GL_RG_INTEGER, GL_INT, false),
    row!(GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, false),
    row!(GL_RGB8I, GL_RGB_INTEGER, GL_BYTE, false),
    row!(GL_RGB8UI, GL_RGB_INTEGER, GL_UNSIGNED_BYTE, false),
    row!(GL_RGB16I, GL_RGB_INTEGER, GL_SHORT, false),
    row!(GL_RGB16UI, GL_RGB_INTEGER, GL_UNSIGNED_SHORT, false),
    row!(GL_RGB32I, GL_RGB_INTEGER, GL_INT, false),
    row!(GL_RGB32UI, GL_RGB_INTEGER, GL_UNSIGNED_INT, false),
    row!(GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, false),
    row!(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, false),
    row!(GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, false),
    row!(GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, false),
    row!(GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, false),
    row!(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, false),
    /* depth */
    row!(GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, false),
    row!(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, false),
    row!(GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, false),
    row!(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, false),
    row!(GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, false),
];

/// The ETC2 and EAC formats and the bytes of one 4x4 block.
const COMPRESSED: [(GLenum, usize); 10] = [
    (GL_COMPRESSED_R11_EAC, 8),
    (GL_COMPRESSED_SIGNED_R11_EAC, 8),
    (GL_COMPRESSED_RG11_EAC, 16),
    (GL_COMPRESSED_SIGNED_RG11_EAC, 16),
    (GL_COMPRESSED_RGB8_ETC2, 8),
    (GL_COMPRESSED_SRGB8_ETC2, 8),
    (GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
    (GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
    (GL_COMPRESSED_RGBA8_ETC2_EAC, 16),
    (GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC, 16),
];

/// `specify` a new 2D texture, ask for its chain and return the error.
fn chain_of(name: &str, specify: impl FnOnce()) -> GLenum {
    let mut tex: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
    }
    specify();
    assert_eq!(err(), GL_NO_ERROR, "{name}: the image");
    // SAFETY: plain GL calls; the name is this function's.
    unsafe {
        glGenerateMipmap(GL_TEXTURE_2D);
        let e = err();
        glDeleteTextures(1, &tex);
        e
    }
}

#[test]
fn every_format_follows_renderable_and_filterable() {
    let _g = context();
    let mut wrong = Vec::new();
    let mut check = |what: String, e: GLenum, ok: bool| {
        let want = if ok { GL_NO_ERROR } else { GL_INVALID_OPERATION };
        if e != want {
            wrong.push(format!("{what}: 0x{e:x}, not 0x{want:x}"));
        }
    };
    for &(name, internal, format, type_, ok) in UNSIZED.iter().chain(SIZED) {
        // SAFETY: plain GL calls; no texels are given.
        let e = chain_of(name, || unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 4, 4, 0, format, type_, core::ptr::null());
        });
        check(format!("glTexImage2D {name}"), e, ok);
    }
    for &(name, internal, _, _, ok) in SIZED {
        // SAFETY: plain GL call.
        let e = chain_of(name, || unsafe { glTexStorage2D(GL_TEXTURE_2D, 3, internal, 4, 4) });
        check(format!("glTexStorage2D {name}"), e, ok);
    }
    let block = [0u8; 16];
    for (internal, bytes) in COMPRESSED {
        let name = format!("0x{internal:x}");
        // SAFETY: `block` holds the one block of a 4x4 image.
        let e = chain_of(&name, || unsafe {
            glCompressedTexImage2D(GL_TEXTURE_2D, 0, internal, 4, 4, 0, bytes as GLsizei, block.as_ptr().cast());
        });
        check(format!("glCompressedTexImage2D {name}"), e, false);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/* ---- the RGB16F chain ---------------------------------------------------- */

/// `f32` as a half; exact for the values of these tests.
fn half(v: f32) -> u16 {
    let h = yakogl::gl::es3_formats::f32_to_half(v);
    assert_eq!(yakogl::gl::es3_formats::half_to_f32(h), v, "{v} is a half");
    h
}

#[test]
fn rgb16f_chain_holds_the_filtered_texels() {
    const W: usize = 8;
    const H: usize = 4;
    let _g = context();
    /* from -36 to 31.5 in steps of 4.5: every mean of a box is a half */
    let mut level: Vec<[f32; 3]> = (0..W * H)
        .map(|i| core::array::from_fn(|c| (((i % W) * 7 + (i / W) * 13 + c * 5) % 16) as f32 * 4.5 - 36.0))
        .collect();
    let texels: Vec<u16> = level.iter().flatten().map(|&v| half(v)).collect();
    assert!(level.iter().flatten().any(|&v| v < 0.0) && level.iter().flatten().any(|&v| v > 1.0));
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; `texels` holds W * H RGB halves.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        let px = texels.as_ptr().cast::<c_void>();
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB16F as GLint, W as GLsizei, H as GLsizei, 0, GL_RGB, GL_HALF_FLOAT, px);
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(err(), GL_NO_ERROR);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (mut w, mut h) = (W, H);
    for l in 1..4 {
        let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
        let (sx, sy) = (w / dw, h / dh);
        level = (0..dw * dh)
            .map(|i| {
                let (x, y) = (i % dw, i / dw);
                core::array::from_fn(|c| {
                    let mut sum = 0.0;
                    for j in 0..sy {
                        for k in 0..sx {
                            sum += level[(y * sy + j) * w + x * sx + k][c];
                        }
                    }
                    sum / (sx * sy) as f32
                })
            })
            .collect();
        (w, h) = (dw, dh);
        let mut got = vec![0f32; w * h * 4];
        // SAFETY: `got` holds w * h RGBA floats.
        unsafe {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, l);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "level {l}");
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_FLOAT, got.as_mut_ptr().cast());
        }
        assert_eq!(err(), GL_NO_ERROR, "level {l}: glReadPixels");
        let want: Vec<f32> = level.iter().flat_map(|p| [p[0], p[1], p[2], 1.0]).collect();
        assert_eq!(got, want, "level {l}");
    }
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(1, &tex);
    }
}
