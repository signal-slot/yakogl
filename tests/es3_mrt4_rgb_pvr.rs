// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Alpha-less colour attachment 3 (GL_RGB8 texture, GL_RGB565 renderbuffer)
//! beside three RGBA8 on the PowerVR host back end at four draw targets, set
//! through the PowerVR test knob `pvr_debug_set_draw_targets(4)` (plan #368,
//! item rgb4-pvr; the counterpart of V3D's es3_mrt4_rgb_v3d).
//!
//! Pinned: the framebuffer is complete, GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE
//! of attachment 3 is 0, a clear with alpha 0.25 reads back with alpha 255,
//! red/green/blue are right, and the surface format the mock back end is
//! handed for render target 3 (what the PowerVR back end turns into the PBE
//! format). Pinned as #[ignore]d defects: the surface format is RGBA8888, not
//! XRGB8888 / RGB565, and an RGB565 attachment reads back unquantised. The
//! PowerVR blends in the shader variant, so the rig sees no per-target blend
//! state; DST_ALPHA on an alpha-less target 3 is not pinned here. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_rgb_pvr
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online,test-knobs

#![cfg(all(
    feature = "host-test",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    feature = "test-knobs",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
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

/// The number of targets of each draw (or clear) the back end was handed.
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// The surface format of each target of the last clear.
static FMTS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Records the targets of each draw; a clear fills every target it names
/// with the clear colour in the target's layout (unorm bytes for a colour
/// surface, the raw 32-bit values for an integer one), rows at the
/// pair-padded pitch.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = d.num_targets.max(1) as usize;
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).push(n);
    if !d.do_clear {
        return 0;
    }
    *FMTS.lock().unwrap_or_else(|e| e.into_inner()) = d.targets[..n].iter().map(|t| t.format).collect();
    for t in &d.targets[..n] {
        if t.gpu == 0 {
            continue;
        }
        let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
        let mut px = vec![0u8; bpp];
        if let Some(l) = backend::gles_surf_int_layout(t.format) {
            let step = l.bits as usize / 8;
            for (ch, v) in d.clear_rgba.iter().enumerate().take(l.channels as usize) {
                px[ch * step..ch * step + step].copy_from_slice(&v.to_bits().to_le_bytes()[..step]);
            }
        } else if t.format == backend::GLES_SURF_RGB565 {
            let q = |v: f32, m: f32| (v.clamp(0.0, 1.0) * m + 0.5) as u16;
            let w = (q(d.clear_rgba[0], 31.0) << 11) | (q(d.clear_rgba[1], 63.0) << 5) | q(d.clear_rgba[2], 31.0);
            px.copy_from_slice(&w.to_le_bytes());
        } else {
            for (ch, v) in d.clear_rgba.iter().enumerate().take(bpp) {
                px[ch] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        let pitch = ((t.w + 1) & !1) as usize;
        let base = t.gpu as *mut u8;
        for y in 0..t.h as usize {
            for x in 0..t.w as usize {
                core::ptr::copy_nonoverlapping(px.as_ptr(), base.add((y * pitch + x) * bpp), bpp);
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-mrt4-rgb-pvr".as_ptr() as *const c_char,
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
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            yakogl::pvr::debug::pvr_debug_set_draw_targets(4);
            assert_eq!(backend::draw_targets(), 4);
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const W: GLsizei = 4;

/// A `W` x `W` 2D texture of `f`.
fn texture(f: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, f, W, W);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexStorage2D {f:#x}");
    tex
}

fn read_rgba8(x: GLint, y: GLint) -> [u8; 4] {
    let mut px = [0xEEu8; 4];
    // SAFETY: room for one RGBA8 pixel.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
    px
}

/// RGBA8 textures at 0-2 and `f3` (a texture, or a renderbuffer when `rb`)
/// at 3, four draw buffers on, read buffer 3.
fn setup(f3: GLenum, rb: bool) -> (GLuint, GLuint) {
    let mut fb = 0;
    let mut obj = 0;
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for i in 0..3 {
            let t = texture(GL_RGBA8);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, t, 0);
        }
        if rb {
            glGenRenderbuffers(1, &mut obj);
            glBindRenderbuffer(GL_RENDERBUFFER, obj);
            glRenderbufferStorage(GL_RENDERBUFFER, f3, W, W);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT3, GL_RENDERBUFFER, obj);
        } else {
            obj = texture(f3);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT3, GL_TEXTURE_2D, obj, 0);
        }
        let bufs: [GLenum; 4] = core::array::from_fn(|i| GL_COLOR_ATTACHMENT0 + i as GLenum);
        glDrawBuffers(4, bufs.as_ptr());
        glReadBuffer(GL_COLOR_ATTACHMENT3);
    }
    assert_eq!(err(), GL_NO_ERROR, "setup {f3:#x}");
    (fb, obj)
}

/// Attachment 3 of `f3`: complete, alpha size 0, a clear with alpha 0.25
/// reads back as `want_rgb` with alpha 255; with `surf`, render target 3 of
/// the clear reached the back end as that surface format.
fn check(f3: GLenum, rb: bool, surf: Option<u8>, want_rgb: [u8; 3]) {
    let _g = context();
    FMTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let (fb, obj) = setup(f3, rb);
    // SAFETY: plain GL calls; one GLint.
    unsafe {
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let mut a = -1;
        glGetFramebufferAttachmentParameteriv(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT3,
            GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
            &mut a,
        );
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(a, 0, "alpha size of attachment 3");
        let c = [0.6f32, 0.2, 1.0, 0.25];
        glClearBufferfv(GL_COLOR, 3, c.as_ptr());
    }
    // SAFETY: plain GL call; the clear is deferred until the flush.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR, "glClearBufferfv");
    let got = FMTS.lock().unwrap_or_else(|e| e.into_inner()).get(3).copied();
    if let Some(surf) = surf {
        assert_eq!(got, Some(surf), "surface format of render target 3");
    }
    let px = read_rgba8(1, 1);
    assert_eq!(px[3], 255, "alpha of an alpha-less attachment reads as 1");
    for (i, (g, w)) in px.iter().zip(want_rgb).enumerate() {
        assert!((*g as i32 - w as i32).abs() <= 1, "channel {i}: got {px:?}, want {want_rgb:?}");
    }
    // SAFETY: names made by the test.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        if rb {
            glDeleteRenderbuffers(1, &obj);
        } else {
            glDeleteTextures(1, &obj);
        }
    }
}

/// The clear colour 0.6, 0.2, 1.0 as unorm8.
const RGB8: [u8; 3] = [153, 51, 255];
/// The same quantised to 565: 0.6 -> 19/31 -> 156, 0.2 -> 13/63 -> 52.
const RGB565: [u8; 3] = [156, 52, 255];

/// An RGB8 texture at attachment 3: alpha 0, alpha-1 read-back, colour.
#[test]
fn rgb8_texture_attachment_3() {
    check(GL_RGB8, false, None, RGB8);
}

/// Today's answer: the back end is handed RGBA8888 for an RGB8 or RGB565
/// attachment (alpha kept in the surface, answered as 1 by the GL core).
#[test]
fn rgb_attachment_3_surface_today() {
    check(GL_RGB8, false, Some(backend::GLES_SURF_RGBA8888), RGB8);
    check(GL_RGB565, true, Some(backend::GLES_SURF_RGBA8888), RGB8);
}

/// Today's answer for an RGB565 renderbuffer: complete, alpha 0 and alpha-1
/// read-back hold, but the colour is held in RGBA8888 and not quantised.
#[test]
fn rgb565_renderbuffer_attachment_3_today() {
    check(GL_RGB565, true, None, RGB8);
}

/// DEFECT: an RGB565 attachment should read back 565-quantised.
#[test]
#[ignore = "defect: an RGB565 attachment 3 is held as RGBA8888, so a clear reads back unquantised (153,51,255 not 156,52,255)"]
fn rgb565_renderbuffer_attachment_3_quantised() {
    check(GL_RGB565, true, None, RGB565);
}

/// DEFECT: the PBE format for RT 3 of an RGB8 attachment is RGBA8888, not
/// the alpha-less XRGB8888.
#[test]
#[ignore = "defect: an RGB8 framebuffer attachment reaches the back end as GLES_SURF_RGBA8888, not XRGB8888"]
fn rgb8_pbe_format_is_rgb() {
    check(GL_RGB8, false, Some(backend::GLES_SURF_XRGB8888), RGB8);
}

/// DEFECT: an RGB565 renderbuffer reaches the back end as RGBA8888, not RGB565.
#[test]
#[ignore = "defect: an RGB565 framebuffer attachment reaches the back end as GLES_SURF_RGBA8888, not GLES_SURF_RGB565"]
fn rgb565_pbe_format_is_rgb() {
    check(GL_RGB565, true, Some(backend::GLES_SURF_RGB565), RGB565);
}
