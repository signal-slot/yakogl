// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ES 3.0 queries, PBE state and clear read-back of GL_RGB10_A2 on the
//! PowerVR (AM62P, BXS-4-64) host build: the PowerVR twin of
//! tests/es3_rgb10a2_queries_v3d.rs, the host test that
//! docs/es3/backend-caps.md 11.6 names for cause S-C (dEQP-GLES3
//! state_query.rbo.renderbuffer_component_size_color, which read 8/8/8/8
//! while the PowerVR mask left the class out).
//!
//! The fix itself is in the tree (`GLES_TEXFMT_RGB10A2` in
//! `backend::PVR_SAMPLED_TEXFMTS`; `pvr::backend::pbe_emit_words` packs the
//! surface A2R10B10G10 from F16 halves, Mesa 26.2.1's
//! `FORMAT(R10G10B10A2_UNORM, A2R10B10G10, F16)`, pvr_arch_formats.c:223).
//! This file holds the three assertions of 11.6 through the GL entry points:
//!
//! - (a) a GL_RGB10_A2 renderbuffer answers RED/GREEN/BLUE/ALPHA_SIZE
//!   10/10/10/2, and a renderbuffer or texture attachment of it the same
//!   (COMPONENT_TYPE GL_UNSIGNED_NORMALIZED, COLOR_ENCODING GL_LINEAR); it
//!   is colour-renderable: `glCheckFramebufferStatus` is COMPLETE and
//!   `glGetInternalformativ(GL_RENDERBUFFER, GL_RGB10_A2, ...)` answers
//!   without an error; RGBA8 answers 8/8/8/8 for contrast;
//! - (b) the draw's PBE STATE_WORD1 has packmode A2R10B10G10 (14),
//!   source_format F16_PER_CHANNEL and norm 1;
//! - (c) a clear to (1, 0.5, 0, 1) reads back through `glReadPixels`
//!   GL_RGBA / GL_UNSIGNED_INT_2_10_10_10_REV as
//!   `0x3ff | 0x200 << 10 | 0 << 20 | 3 << 30`.
//!
//! HOST-ONLY: for (c) the stand-in back end stores what the PBE would. It
//! takes the clear's halves from the PowerVR's own
//! `pvr::backend::clear_uniform` for the surface and packs them A2R10B10G10
//! (round(v * 1023), round(v * 3)); the silicon's word is the board run's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_rgb10a2_queries_pvr
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, GLES_SURF_RGB10_A2};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::{clear_uniform, pbe_emit_words};
use yakogl::pvr::csbgen as csb;

/* ---- a context on the host: the smallest OSAL and backend that make one --- */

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

/// An IEEE half's value (normal, subnormal or zero; the clear's halves are
/// in [0, 1]).
fn half(h: u32) -> f32 {
    let (e, m) = ((h >> 10) & 0x1f, (h & 0x3ff) as f32);
    let v = if e == 0 { m * (2.0f32).powi(-24) } else { (1.0 + m / 1024.0) * (2.0f32).powi(e as i32 - 15) };
    if h & 0x8000 != 0 {
        -v
    } else {
        v
    }
}

/// The A2R10B10G10 word the PBE stores for the clear of an RGB10_A2 target:
/// the four halves the PowerVR loads for it (`clear_uniform`, two dwords),
/// normalised to 10/10/10/2 bits.
fn pbe_word_of_clear(c: &[f32; 4]) -> u32 {
    let [d0, d1, _, _] = clear_uniform(GLES_SURF_RGB10_A2, c);
    let h = [d0 & 0xffff, d0 >> 16, d1 & 0xffff, d1 >> 16].map(half);
    let q = |v: f32, max: f32| (v.clamp(0.0, 1.0) * max).round() as u32;
    q(h[0], 1023.0) | q(h[1], 1023.0) << 10 | q(h[2], 1023.0) << 20 | q(h[3], 3.0) << 30
}

/// The stand-in "GPU": a clear into a 10/10/10/2 target stores the PBE's
/// word in every pixel, rows at the pair-padded pitch; anything else is
/// left alone.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let t = &d.targets[0];
    if t.format != GLES_SURF_RGB10_A2 || t.gpu == 0 || !d.do_clear || d.index_count != 0 {
        return 0;
    }
    let word = pbe_word_of_clear(&d.clear_rgba);
    let pitch = ((t.w + 1) & !1) as usize;
    let base = t.gpu as *mut u32;
    for y in 0..t.h as usize {
        for x in 0..t.w as usize {
            base.add(y * pitch + x).write_unaligned(word);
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
    name: c"es3-rgb10a2-queries-pvr".as_ptr() as *const c_char,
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
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    while err() != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const NULL: *const c_void = core::ptr::null();
const N: GLsizei = 4;

const ATT_SIZES: [GLenum; 4] = [
    GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
];
const RB_SIZES: [GLenum; 4] =
    [GL_RENDERBUFFER_RED_SIZE, GL_RENDERBUFFER_GREEN_SIZE, GL_RENDERBUFFER_BLUE_SIZE, GL_RENDERBUFFER_ALPHA_SIZE];

#[derive(Clone, Copy)]
enum Kind {
    Texture,
    Renderbuffer,
}

const KINDS: [(Kind, &str); 2] = [(Kind::Texture, "texture"), (Kind::Renderbuffer, "renderbuffer")];

struct Target {
    internalformat: GLenum,
    sizes: [GLint; 4],
    name: &'static str,
}

const TARGETS: [Target; 2] = [
    Target { internalformat: GL_RGB10_A2, sizes: [10, 10, 10, 2], name: "RGB10_A2" },
    Target { internalformat: GL_RGBA8, sizes: [8, 8, 8, 8], name: "RGBA8" },
];

fn upload_pair(internalformat: GLenum) -> (GLenum, GLenum) {
    if internalformat == GL_RGB10_A2 {
        (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV)
    } else {
        (GL_RGBA, GL_UNSIGNED_BYTE)
    }
}

/// Runs `f` with a new framebuffer bound to GL_FRAMEBUFFER whose colour
/// attachment 0 is a new N x N `t` texture (level 0) or renderbuffer --
/// complete, asserted -- then deletes them.
fn with_target<R>(t: &Target, kind: Kind, f: impl FnOnce() -> R) -> R {
    let (mut fb, mut obj) = (0, 0);
    let (format, type_) = upload_pair(t.internalformat);
    // SAFETY: room for one name each; no pixels; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            Kind::Texture => {
                glGenTextures(1, &mut obj);
                glBindTexture(GL_TEXTURE_2D, obj);
                glTexImage2D(GL_TEXTURE_2D, 0, t.internalformat as GLint, N, N, 0, format, type_, NULL);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, obj, 0);
            }
            Kind::Renderbuffer => {
                glGenRenderbuffers(1, &mut obj);
                glBindRenderbuffer(GL_RENDERBUFFER, obj);
                glRenderbufferStorage(GL_RENDERBUFFER, t.internalformat, N, N);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, obj);
            }
        }
        assert_eq!(err(), GL_NO_ERROR, "{} setup", t.name);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{} complete", t.name);
    }
    let r = f();
    // SAFETY: the names are the ones made above.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        match kind {
            Kind::Texture => glDeleteTextures(1, &obj),
            Kind::Renderbuffer => glDeleteRenderbuffers(1, &obj),
        }
    }
    r
}

fn attachment(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one integer.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "attachment pname {pname:#x}");
    v
}

/// The premise: the PowerVR's sampled mask holds the class, so the GL core
/// hands GL_RGB10_A2 over as its own surface rather than as RGBA8.
#[test]
fn powervr_build_has_the_class() {
    let _g = context();
    assert_ne!(backend::PVR_SAMPLED_TEXFMTS & backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGB10A2), 0);
    assert!(backend::rt_format_drawable(GLES_SURF_RGB10_A2), "the class's bit makes the surface drawable");
}

/// (a) ES 3.0 6.1.14: an RGB10_A2 renderbuffer is 10/10/10/2 and keeps the
/// internal format it was named by (dEQP state_query.rbo.
/// renderbuffer_component_size_color); RGBA8 says eight.
#[test]
fn renderbuffer_sizes_and_internal_format() {
    let _g = context();
    for t in &TARGETS {
        let (mut rb, mut sizes, mut format) = (0, [-1; 4], 0);
        // SAFETY: room for one name and one integer each; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, t.internalformat, N, N);
            assert_eq!(err(), GL_NO_ERROR, "{} storage", t.name);
            for (s, p) in sizes.iter_mut().zip(RB_SIZES) {
                glGetRenderbufferParameteriv(GL_RENDERBUFFER, p, s);
                assert_eq!(err(), GL_NO_ERROR, "{} pname {p:#x}", t.name);
            }
            glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_INTERNAL_FORMAT, &mut format);
            assert_eq!(err(), GL_NO_ERROR, "{} INTERNAL_FORMAT", t.name);
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            glDeleteRenderbuffers(1, &rb);
        }
        assert_eq!(sizes, t.sizes, "{} RENDERBUFFER_RED/GREEN/BLUE/ALPHA_SIZE", t.name);
        assert_eq!(format as GLenum, t.internalformat, "{} RENDERBUFFER_INTERNAL_FORMAT", t.name);
    }
}

/// (a) ES 3.0 6.1.13: the attachment's component sizes match the store, for
/// a renderbuffer and a texture attachment alike, and both are complete
/// (table 3.13: GL_RGB10_A2 is colour-renderable).
#[test]
fn attachment_sizes_and_completeness() {
    let _g = context();
    for t in &TARGETS {
        for (kind, k) in KINDS {
            let got = with_target(t, kind, || {
                let sizes = ATT_SIZES.map(attachment);
                let ds = (
                    attachment(GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE),
                    attachment(GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE),
                );
                let ct = attachment(GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE);
                let enc = attachment(GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING);
                (sizes, ds, ct, enc)
            });
            assert_eq!(got.0, t.sizes, "{} {k} attachment RED/GREEN/BLUE/ALPHA_SIZE", t.name);
            assert_eq!(got.1, (0, 0), "{} {k} attachment DEPTH/STENCIL_SIZE", t.name);
            assert_eq!(got.2, GL_UNSIGNED_NORMALIZED as GLint, "{} {k} COMPONENT_TYPE", t.name);
            assert_eq!(got.3, GL_LINEAR as GLint, "{} {k} COLOR_ENCODING", t.name);
        }
    }
}

/// (a) ES 3.0 6.1.15: GL_RGB10_A2 is a renderable format the internal-format
/// query knows: NUM_SAMPLE_COUNTS and SAMPLES answer without an error, as
/// many counts as NUM_SAMPLE_COUNTS says.
#[test]
fn internalformat_query_knows_rgb10a2() {
    let _g = context();
    let mut n = -1;
    // SAFETY: room for one integer.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, GL_RGB10_A2, GL_NUM_SAMPLE_COUNTS, 1, &mut n) };
    assert_eq!(err(), GL_NO_ERROR, "GL_NUM_SAMPLE_COUNTS of GL_RGB10_A2");
    assert!((1..=8).contains(&n), "NUM_SAMPLE_COUNTS {n}");
    let mut samples = [-1; 8];
    // SAFETY: room for eight integers.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, GL_RGB10_A2, GL_SAMPLES, 8, samples.as_mut_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "GL_SAMPLES of GL_RGB10_A2");
    assert!(samples[..n as usize].iter().all(|&s| s >= 1), "{samples:?}");
}

/// (b) The PBE's STATE_WORD1 of an RGB10_A2 target (pbestate.xml: packmode
/// [7:12], norm [13], source_format [19]): A2R10B10G10, normalised, F16 per
/// channel -- Mesa's row and pvr_arch_pbe_get_src_format_and_gamma's choice
/// for a channel wider than 8 bits.
#[test]
fn pbe_state_word1_is_a2r10b10g10_f16_norm() {
    assert_eq!(csb::ROGUE_PBESTATE_PACKMODE_A2R10B10G10, 14);
    let [_, w1] = pbe_emit_words(0x80_0000_1000, GLES_SURF_RGB10_A2, 0, 0);
    let (packmode, norm, source_format) = ((w1 >> 7) & 0x3f, (w1 >> 13) & 1, (w1 >> 19) & 1);
    assert_eq!(packmode, csb::ROGUE_PBESTATE_PACKMODE_A2R10B10G10, "packmode");
    assert_eq!(source_format, csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL, "source_format");
    assert_eq!(norm, 1, "norm");
}

/// (c) A clear to (1, 0.5, 0, 1) of a GL_RGB10_A2 renderbuffer and of a
/// GL_RGB10_A2 texture reaches the back end as the 10/10/10/2 surface and
/// reads back as 0x3ff | 0x200 << 10 | 0 << 20 | 3 << 30 in every pixel.
#[test]
fn clear_reads_back_the_ten_bit_word() {
    let _g = context();
    /* R 0x3ff, G 0x200 (0.5 * 1023 = 511.5 rounds up), B 0, A 3 */
    let want: u32 = 0x3ff | 0x200 << 10 | 3 << 30;
    assert_eq!(pbe_word_of_clear(&[1.0, 0.5, 0.0, 1.0]), want, "the halves the PowerVR loads for the clear");
    for (kind, k) in KINDS {
        let words = with_target(&TARGETS[0], kind, || {
            let mut px = vec![0u32; (N * N) as usize];
            // SAFETY: room for N x N packed pixels; plain GL calls.
            unsafe {
                glClearColor(1.0, 0.5, 0.0, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
                assert_eq!(err(), GL_NO_ERROR, "{k} clear");
                glReadPixels(0, 0, N, N, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, px.as_mut_ptr() as *mut c_void);
                assert_eq!(err(), GL_NO_ERROR, "{k} glReadPixels RGBA / UNSIGNED_INT_2_10_10_10_REV");
                glClearColor(0.0, 0.0, 0.0, 0.0);
            }
            px
        });
        for (i, &p) in words.iter().enumerate() {
            assert_eq!(p, want, "{k} pixel {i}: {p:#010x}");
        }
    }
}
