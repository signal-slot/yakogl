// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a texture re-layout that keeps a level
//! waits for the render into it (issue #24). A level defined before level 0
//! can show that the chain has another shape: the GL core lays the texture
//! out again and copies the levels that still fit on the CPU. A level
//! rendered into and only flushed must be waited for first, or the copy
//! takes the texels from before the render. A re-layout that keeps no level
//! reads nothing and waits for nothing.
//!
//! The stand-in OSAL completes a kick only when something waits for it, and
//! only then do the "rendered" texels appear in the level's storage (the
//! whole level, so its layout does not matter).
//!
//! The four re-layouts: glTexImage2D of level 0 and of a level above it,
//! glTexImage3D (3D) of level 0 and of a level above it.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_relayout_waits
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context::GlTexture;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The texels uploaded, and the ones the render writes.
const UPLOADED: u8 = 33;
const RENDERED: u8 = 99;

/* ---- the stand-in OSAL -------------------------------------------------- */

/// A render the GPU has not done yet: it writes [`RENDERED`] over
/// `len` bytes at `gpu + off` when the CPU waits for `fence`.
struct Render {
    fence: i64,
    gpu: u64,
    off: usize,
    len: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    submitted: i64,
    completed: i64,
    waits: u32,
    renders: Vec<Render>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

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
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    if unsafe { (*(kick as *const GcKick)).magic } != GC_KICK_MAGIC {
        return -22;
    }
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
        let done = p.completed;
        let (now, later): (Vec<Render>, Vec<Render>) =
            core::mem::take(&mut p.renders).into_iter().partition(|r| r.fence <= done);
        p.renders = later;
        for r in now {
            /* storage freed meanwhile takes no texels */
            if let Some(mem) = p.allocs.get_mut(&r.gpu) {
                assert!(r.off + r.len <= mem.len() * 8, "the level lies in its storage");
                // SAFETY: inside the allocation, checked above.
                unsafe { core::ptr::write_bytes((mem.as_mut_ptr() as *mut u8).add(r.off), RENDERED, r.len) };
            }
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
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
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.renders.clear());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the texture -------------------------------------------------------- */

/// A level's size; the depth of a 2D texture is 1.
type Size = (u32, u32, u32);

fn texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(target, name);
    }
    name
}

/// glTexImage2D / glTexImage3D of level `l`, every byte [`UPLOADED`].
fn define(target: GLenum, l: u32, (w, h, d): Size) {
    let img = vec![UPLOADED; (w * h * d * 4) as usize];
    let (l, w, h, d) = (l as GLint, w as GLsizei, h as GLsizei, d as GLsizei);
    let (internal, p) = (GL_RGBA8 as GLint, img.as_ptr().cast());
    // SAFETY: plain GL calls; `img` holds the level's texels.
    unsafe {
        if target == GL_TEXTURE_3D {
            glTexImage3D(target, l, internal, w, h, d, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        } else {
            glTexImage2D(target, l, internal, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        }
    }
    no_error("glTexImage");
}

fn live(target: GLenum) -> &'static GlTexture {
    let c = yakogl::gl::context::current().expect("a current context");
    c.objs_ref().textures.iter().find(|t| t.used && t.target == target).expect("the texture")
}

/// A framebuffer with layer 0 of level `l` attached, left bound.
fn attach(target: GLenum, name: GLuint, l: u32) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        if target == GL_TEXTURE_3D {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, l as GLint, 0);
        } else {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, name, l as GLint);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    fb
}

/// Render into level `l` and glFlush: the kick is submitted, and its texels
/// appear when it is waited for.
fn render_and_flush(target: GLenum, name: GLuint, l: u32) {
    let fb = attach(target, name, l);
    let before = with_platform(|p| p.submitted);
    // SAFETY: plain GL calls.
    unsafe {
        let c = f32::from(RENDERED) / 255.0;
        glClearColor(c, c, c, c);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("render");
    let t = live(target);
    let off = t.level_off[l as usize] as usize;
    let end = t.level_off.get(l as usize + 1).map(|&o| o as usize).filter(|&o| o > off).unwrap_or(t.mem.size);
    with_platform(|p| {
        assert!(p.submitted > before, "glFlush submitted the render");
        assert!(p.completed < p.submitted, "the render is pending");
        p.renders.push(Render { fence: p.submitted, gpu: t.mem.gpu, off, len: end - off });
    });
}

/// The first texel of level `l`, read back.
fn first_texel(target: GLenum, name: GLuint, l: u32) -> [u8; 4] {
    let fb = attach(target, name, l);
    let mut out = [0u8; 4];
    // SAFETY: plain GL calls; `out` holds one RGBA8 pixel.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("glReadPixels");
    out
}

/// Level `rendered.0` is defined, rendered into and flushed; level
/// `then.0` defined at `then.1` lays the texture out again. The waits that
/// definition made, and whether the level is still defined.
fn relayout(target: GLenum, rendered: (u32, Size), then: (u32, Size)) -> (u32, bool, GLuint) {
    let name = texture(target);
    define(target, rendered.0, rendered.1);
    render_and_flush(target, name, rendered.0);
    let chain = |t: &GlTexture| (t.width, t.height, t.layers, t.chain_levels);
    let old = chain(live(target));
    let waits = with_platform(|p| p.waits);
    define(target, then.0, then.1);
    assert_ne!(chain(live(target)), old, "the texture was laid out again");
    let waits = with_platform(|p| p.waits) - waits;
    (waits, live(target).level_defined >> rendered.0 & 1 != 0, name)
}

/// The re-layout keeps the rendered level: it holds the rendered texels.
fn keeps(target: GLenum, rendered: (u32, Size), then: (u32, Size)) {
    on_gc7000(|| {
        let (_, defined, name) = relayout(target, rendered, then);
        assert!(defined, "level {} is kept", rendered.0);
        assert_eq!(first_texel(target, name, rendered.0), [RENDERED; 4], "the kept level {}", rendered.0);
    });
}

/// The re-layout keeps no level: it waits for nothing.
fn drops(target: GLenum, rendered: (u32, Size), then: (u32, Size)) {
    on_gc7000(|| {
        let (waits, defined, _) = relayout(target, rendered, then);
        assert!(!defined, "level {} is dropped", rendered.0);
        assert_eq!(waits, 0, "a re-layout that keeps no level waits for nothing");
    });
}

/* Level 3 at 4x1 implies a 32x8 chain; level 1 of a 3D texture at 4x4x4 an
 * 8x8x8 one, level 2 at 2x2x2 as well. */
const LEVEL_3: (u32, Size) = (3, (4, 1, 1));
const LEVEL_1_3D: (u32, Size) = (1, (4, 4, 4));
const LEVEL_2_3D: (u32, Size) = (2, (2, 2, 2));

#[test]
fn level_2_keeps_the_render_into_level_3() {
    /* 32x4: level 3 stays 4x1 */
    keeps(GL_TEXTURE_2D, LEVEL_3, (2, (8, 1, 1)));
}

#[test]
fn level_0_keeps_the_render_into_level_3() {
    keeps(GL_TEXTURE_2D, LEVEL_3, (0, (32, 4, 1)));
}

#[test]
fn level_0_keeps_the_render_into_level_1_of_a_3d_texture() {
    /* 9x8x8: level 1 stays 4x4x4 */
    keeps(GL_TEXTURE_3D, LEVEL_1_3D, (0, (9, 8, 8)));
}

#[test]
fn level_1_keeps_the_render_into_level_2_of_a_3d_texture() {
    /* 10x8x8: level 2 stays 2x2x2 */
    keeps(GL_TEXTURE_3D, LEVEL_2_3D, (1, (5, 4, 4)));
}

#[test]
fn level_2_that_drops_level_3_does_not_wait() {
    /* 12x12: level 3 would be 1x1 */
    drops(GL_TEXTURE_2D, LEVEL_3, (2, (3, 3, 1)));
}

#[test]
fn level_0_that_drops_level_3_does_not_wait() {
    drops(GL_TEXTURE_2D, LEVEL_3, (0, (5, 5, 1)));
}

#[test]
fn level_0_that_drops_level_1_of_a_3d_texture_does_not_wait() {
    /* 16x16x16: level 1 would be 8x8x8 */
    drops(GL_TEXTURE_3D, LEVEL_1_3D, (0, (16, 16, 16)));
}

#[test]
fn level_1_that_drops_level_2_of_a_3d_texture_does_not_wait() {
    /* 6x6x6: level 2 would be 1x1x1 */
    drops(GL_TEXTURE_3D, LEVEL_2_3D, (1, (3, 3, 3)));
}
