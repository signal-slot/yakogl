// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the cause of the
//! gc-derivate-basic-highp family, dEQP-GLES3
//! `shaders.derivate.{dfdx,dfdy,fwidth}.texture.basic.*_highp`
//! (tools/cts/x2-gles3-families/gc-derivate-basic-highp.txt).
//!
//! dEQP's highp texture cases sample a GL_RGBA32F texture (its lowp and
//! mediump ones a GL_RGBA16F one) holding a gradient across the viewport,
//! one texel per pixel, NEAREST, and compare the derivative of the sampled
//! value against the f32 step between neighbouring texels. Until 681b728b
//! ("gl: store GL_RGBA32F in the 128-bit class on the GC7000UL") the GL core
//! held GL_RGBA32F as halves on every back end, so the GC sampled
//! half-float texels: a step of the highp gradient (texel values between
//! -97 and 76) is quantised to fp16's 1/32 near 64, and the highp cases
//! failed while the mediump ones, already halves in dEQP itself, passed. The
//! X2 slices show it: 2026-12-14-x2-gles3-05769bf2-rows30-30 (before)
//! fails them, 2026-12-14-imx8mp-gles3-x2-5b091df8-rows28-34 (after) passes
//! all of them. Since then the texture is stored as given, 16 bytes a texel,
//! and sampled as two G32R32F planes (8f019dae,
//! docs/notes/gc-128bit-texture-sampling.md).
//!
//! Pinned here, through the public GL entry points on the stand-in OSAL:
//! dEQP's highp texture is stored in the RGBA32F class with every texel
//! bit-exact, so the step between neighbouring texels (what dFdx and dFdy of
//! `tex.x`, `tex.xy`, ... read) is the f32 step dEQP's reference uses, and
//! the same gradient stored as halves would not be (the test checks it would
//! tell the two apart). Not pinned: the sampling on the board, which is the
//! X2 rerun's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_derivate_highp
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC || !p.allocs.contains_key(&k.stream_gpu) {
            return -22;
        }
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage (issue #24) */
        yakogl::vivante::owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::owned::set_enabled(false);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- dEQP's highp texture ---------------------------------------------------- */

/// dEQP's viewport side for these cases (its render target is at most
/// 128x128; any side shows the step).
const SIDE: u32 = 64;

/// `TextureDerivateCase::init`'s highp value range.
const MIN: [f32; 4] = [-97.0, 0.2, 71.0, 74.0];
const MAX: [f32; 4] = [-13.2, -77.0, 44.0, 76.0];

/// Texel (x, y) of dEQP's gradient, computed as dEQP computes it in f32.
fn deqp_texel(x: u32, y: u32) -> [f32; 4] {
    let xf = (x as f32 + 0.5) / SIDE as f32;
    let yf = (y as f32 + 0.5) / SIDE as f32;
    let s = [xf + yf / 2.0, yf + xf / 2.0, (xf + yf) / 2.0, 1.0 - (xf + yf) / 2.0];
    core::array::from_fn(|c| MIN[c] + (MAX[c] - MIN[c]) * s[c])
}

/// The nearest half-float value of `v` (round to nearest even), as f32.
fn as_half(v: f32) -> f32 {
    let b = v.to_bits();
    let exp = ((b >> 23) & 0xff) as i32 - 127;
    if v == 0.0 || !(-14..16).contains(&exp) {
        return v; /* not reached by the gradient's range */
    }
    let drop = 13;
    let half = 1u32 << (drop - 1);
    let rem = b & ((1 << drop) - 1);
    let mut kept = b >> drop;
    if rem > half || (rem == half && kept & 1 == 1) {
        kept += 1;
    }
    f32::from_bits(kept << drop)
}

/// The stored RGBA32F texel (x, y) of level 0 of `tex`.
fn stored(tex: GLuint, x: u32, y: u32) -> [f32; 4] {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    /* owned tiled storage: the texel through the owned layout, its two planes put together */
    let lay = yakogl::vivante::owned::layout_of(
        yakogl::backend::GLES_TEXTYPE_2D,
        t.texfmt,
        t.width,
        t.height,
        u32::from(t.layers),
        t.chain_levels,
    )
    .expect("an owned 128-bit layout");
    // SAFETY: the texture's own CPU mapping, `size` bytes.
    let storage = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
    let mut b = [0u8; 16];
    yakogl::vivante::owned::read_rect(&lay, storage, 0, 0, x, y, 1, 1, &mut b, 16);
    core::array::from_fn(|k| f32::from_ne_bytes([b[4 * k], b[4 * k + 1], b[4 * k + 2], b[4 * k + 3]]))
}

/// dEQP's highp gradient uploaded as GL_RGBA32F.
fn deqp_highp_texture() -> GLuint {
    let mut texels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            texels.extend_from_slice(&deqp_texel(x, y));
        }
    }
    let mut tex = 0;
    let s = SIDE as i32;
    // SAFETY: room for one name; `texels` holds SIDE x SIDE RGBA floats.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA32F as GLint,
            s,
            s,
            0,
            GL_RGBA,
            GL_FLOAT,
            texels.as_ptr() as *const c_void,
        );
        assert_eq!(yakogl::gl::state::glGetError(), GL_NO_ERROR, "glTexImage2D(GL_RGBA32F)");
    }
    tex
}

/// dEQP's highp texture is stored in the 128-bit class, 16 bytes a texel,
/// not as halves (the cause the family's rule file names).
#[test]
fn deqp_highp_texture_is_stored_as_full_floats() {
    on_gc7000(|| {
        let tex = deqp_highp_texture();
        let c = context::current().expect("a current context");
        let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
        let t = c.texture_object(slot).expect("a texture object");
        assert_eq!(
            t.texfmt, GLES_TEXFMT_RGBA32F,
            "GL_RGBA32F in its own class, not GLES_TEXFMT_RGBA16F ({GLES_TEXFMT_RGBA16F})"
        );
        assert_eq!(t.bpp, 16, "16 bytes a texel");
        for y in 0..SIDE {
            for x in 0..SIDE {
                let (got, want) = (stored(tex, x, y), deqp_texel(x, y));
                assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits), "texel ({x}, {y}) bit-exact");
            }
        }
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &tex) };
    });
}

/// The steps dFdx and dFdy read between neighbouring stored texels are
/// dEQP's f32 steps, for every channel the float/vec2/vec3/vec4 cases read;
/// the same gradient held as halves is off by far more than highp allows,
/// so the check tells the two storages apart.
#[test]
fn neighbour_steps_are_the_f32_steps() {
    on_gc7000(|| {
        let tex = deqp_highp_texture();
        /* dEQP's highp derivative threshold is relative to the step and
         * well under 1e-3 of it; the f32 steps of the stored texels are
         * the reference's to its rounding */
        let rel = |a: f32, b: f32| (a - b).abs() / b.abs().max(1e-6);
        let mut worst_half = 0f32;
        for y in 0..SIDE - 1 {
            for x in 0..SIDE - 1 {
                let (here, right, up) = (stored(tex, x, y), stored(tex, x + 1, y), stored(tex, x, y + 1));
                let (r_here, r_right, r_up) = (deqp_texel(x, y), deqp_texel(x + 1, y), deqp_texel(x, y + 1));
                for k in 0..4 {
                    let (dx, dy) = (right[k] - here[k], up[k] - here[k]);
                    let (rdx, rdy) = (r_right[k] - r_here[k], r_up[k] - r_here[k]);
                    assert!(rel(dx, rdx) < 1e-3, "dFdx lane {k} at ({x}, {y}): {dx} against {rdx}");
                    assert!(rel(dy, rdy) < 1e-3, "dFdy lane {k} at ({x}, {y}): {dy} against {rdy}");
                    let hdx = as_half(r_right[k]) - as_half(r_here[k]);
                    worst_half = worst_half.max(rel(hdx, rdx));
                }
            }
        }
        assert!(worst_half > 0.05, "halves would give steps off by {worst_half}: the check would not tell them apart");
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &tex) };
    });
}
