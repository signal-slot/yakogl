// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A GL_SRGB8_ALPHA8 texture at GL_COLOR_ATTACHMENT3 on the PowerVR host
//! back end at four draw targets (plan #368, RC14, item srgb4-pvr). The
//! count is set through the PowerVR test knob `pvr_debug_set_draw_targets(4)`
//! (`set_draw_targets`, the file's one write of it), as tests/es3_mrt4_pvr.rs
//! does; the stand-in `backend::HOST_DRAW_TARGETS` is left alone.
//!
//! The rig is tests/es3_mrt4_texdel_pvr.rs': a mock back end that fills the
//! targets a clear names (`clear_target_mask`) with the clear colour. The GL
//! core hands the colour over linear; on the GPU the PBE encodes an sRGB
//! render target on store (REG_WORD0 `gamma`, pinned per target by
//! tests/es3_mrt4_formats_pvr.rs). The mock stands in for that: a target
//! whose format is `GLES_SURF_SRGB8_A8` gets the sRGB curve on red, green
//! and blue, alpha linear.
//!
//! Pinned: the framebuffer (RGBA8 at 0-2, SRGB8_ALPHA8 at 3) is complete,
//! 4 x 32 bits fitting the four output registers
//! (docs/notes/pvr-mrt4-budget.md); GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING
//! answers GL_LINEAR at 0-2 and GL_SRGB at 3; glClearBufferfv(GL_COLOR, 3, linear 0.5) reaches the
//! back end as linear 0.5 aimed at render target 3 alone, whose format is the
//! sRGB surface; read back through glReadBuffer(GL_COLOR_ATTACHMENT3) the
//! byte is the encoded one (188), not 128; attachments 0-2 keep their own
//! clears. HOST-ONLY: what the PBE stores is not seen.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_srgb_pvr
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

/// What one clear handed to the back end: the colour, the target mask and
/// each target's surface format.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    rgba: [f32; 4],
    mask: u8,
    formats: Vec<u8>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The sRGB encode of a linear value, the PBE `gamma` stand-in (ES 3.0
/// eq. 4.4, nearest byte).
fn srgb_byte(l: f32) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// Records each clear; fills every target it names (`clear_target_mask`, 0:
/// all) with the clear colour as unorm bytes, sRGB-encoded on red, green
/// and blue for the sRGB surface, rows at the pair-padded pitch.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if !d.do_clear {
        return 0;
    }
    let n = d.num_targets.max(1) as usize;
    SEEN.lock().unwrap().push(Seen {
        rgba: d.clear_rgba,
        mask: d.clear_target_mask,
        formats: d.targets[..n].iter().map(|t| t.format).collect(),
    });
    for (k, t) in d.targets[..n].iter().enumerate() {
        if t.gpu == 0 || (d.clear_target_mask != 0 && d.clear_target_mask & (1 << k) == 0) {
            continue;
        }
        let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
        let srgb = backend::gles_surf_is_srgb(t.format);
        let mut px = vec![0u8; bpp];
        for (ch, v) in d.clear_rgba.iter().enumerate().take(bpp) {
            px[ch] = if srgb && ch < 3 { srgb_byte(*v) } else { (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 };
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
    name: c"es3-mrt4-srgb-pvr".as_ptr() as *const c_char,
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

/// THE one write of the draw-target count in this file: the PowerVR test
/// knob, as the AM62P images call it.
fn set_draw_targets(n: u8) {
    yakogl::pvr::debug::pvr_debug_set_draw_targets(i32::from(n));
    assert_eq!(backend::draw_targets(), usize::from(n));
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        set_draw_targets(4);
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
        glFinish();
    }
    SEEN.lock().unwrap().clear();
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

/// A bound framebuffer with RGBA8 textures at attachments 0-2 and
/// SRGB8_ALPHA8 at attachment 3, all four draw buffers on.
fn fbo() -> (GLuint, [GLuint; 4]) {
    let texs = [texture(GL_RGBA8), texture(GL_RGBA8), texture(GL_RGBA8), texture(GL_SRGB8_ALPHA8)];
    let mut fb = 0;
    // SAFETY: room for one name; the textures are 2D level 0.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, t) in texs.iter().enumerate() {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_TEXTURE_2D, *t, 0);
        }
        let bufs: [GLenum; 4] = core::array::from_fn(|i| GL_COLOR_ATTACHMENT0 + i as GLenum);
        glDrawBuffers(4, bufs.as_ptr());
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer setup");
    (fb, texs)
}

fn release(fb: GLuint, texs: [GLuint; 4]) {
    // SAFETY: names made by the test.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(4, texs.as_ptr());
    }
}

/// Pixel (1, 1) of the bound framebuffer's attachment `slot`, read through
/// glReadBuffer as RGBA / UNSIGNED_BYTE.
fn read_slot(slot: GLenum) -> [u8; 4] {
    let mut px = [0xEEu8; 4];
    // SAFETY: room for one RGBA8 pixel.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + slot);
        glReadPixels(1, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "glReadBuffer / glReadPixels slot {slot}");
    px
}

fn att_param(slot: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one GLint.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + slot, pname, &mut v) };
    v
}

fn clear_buffer(slot: GLint, c: [f32; 4]) {
    // SAFETY: four floats.
    unsafe { glClearBufferfv(GL_COLOR, slot, c.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glClearBufferfv slot {slot}");
}

fn finish() {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
}

#[test]
fn four_targets_with_srgb_at_3_are_complete() {
    let _g = context();
    let mut max = 0;
    // SAFETY: one GLint each.
    unsafe { glGetIntegerv(GL_MAX_DRAW_BUFFERS, &mut max) };
    assert_eq!(max, 4, "GL_MAX_DRAW_BUFFERS");
    // SAFETY: one GLint.
    unsafe { glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max) };
    assert_eq!(max, 4, "GL_MAX_COLOR_ATTACHMENTS");
    let (fb, texs) = fbo();
    // SAFETY: plain GL call.
    let st = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "RGBA8 x3 + SRGB8_ALPHA8: four 32-bit registers");
    assert_eq!(err(), GL_NO_ERROR);
    release(fb, texs);
}

#[test]
fn color_encoding_is_srgb_at_3_only() {
    let _g = context();
    let (fb, texs) = fbo();
    for slot in 0..3 {
        assert_eq!(att_param(slot, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_LINEAR as GLint, "slot {slot}");
    }
    assert_eq!(att_param(3, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_SRGB as GLint, "slot 3");
    assert_eq!(att_param(3, GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE), 8);
    assert_eq!(att_param(3, GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE), 8);
    assert_eq!(att_param(3, GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE), GL_UNSIGNED_NORMALIZED as GLint);
    assert_eq!(err(), GL_NO_ERROR);
    release(fb, texs);
}

/// The clear of slot 3 leaves the GL core linear, aimed at render target 3
/// alone, whose surface is the sRGB one; the other targets are RGBA8.
#[test]
fn clear_of_slot_3_reaches_render_target_3_linear() {
    let _g = context();
    let (fb, texs) = fbo();
    clear_buffer(3, [0.5, 0.5, 0.5, 0.5]);
    finish();
    let seen = SEEN.lock().unwrap().clone();
    let last = seen.last().expect("a clear reached the back end");
    assert_eq!(last.mask, 1 << 3, "clear_target_mask: render target 3 alone ({seen:?})");
    assert_eq!(last.rgba, [0.5, 0.5, 0.5, 0.5], "the clear colour stays linear");
    assert_eq!(last.formats.len(), 4, "four targets");
    assert!(backend::gles_surf_is_srgb(last.formats[3]), "target 3 is the sRGB surface: {:?}", last.formats);
    for (k, format) in last.formats.iter().enumerate().take(3) {
        assert_eq!(*format, backend::GLES_SURF_RGBA8888, "target {k} format");
    }
    release(fb, texs);
}

/// Linear 0.5 on slot 3 reads back as the sRGB byte 188 (alpha 128,
/// linear), while slots 0-2 keep their own clears.
#[test]
fn srgb_clear_of_slot_3_reads_back_encoded_and_others_keep_theirs() {
    let _g = context();
    let (fb, texs) = fbo();
    let own: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
    for (i, c) in own.iter().enumerate() {
        clear_buffer(i as GLint, *c);
    }
    clear_buffer(3, [0.5, 0.5, 0.5, 0.5]);
    finish();
    let px = read_slot(3);
    for (ch, b) in px.iter().take(3).enumerate() {
        assert!((187..=189).contains(b), "slot 3 channel {ch}: {px:?}, want about 188 (sRGB of 0.5), not 128");
    }
    assert!((127..=128).contains(&px[3]), "slot 3 alpha is linear: {px:?}");
    let want: [[u8; 4]; 3] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    for (i, w) in want.iter().enumerate() {
        assert_eq!(read_slot(i as GLenum), *w, "slot {i} keeps its own clear");
    }
    release(fb, texs);
}
