// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBlitFramebuffer depth and stencil to and from the window (the default
//! framebuffer) through the GL API over the GC7000UL (Vivante) host back end,
//! item window-test-gc. The window path of the GL core (`DepthSource::Window`,
//! `PlaneDst::Window`; docs/notes/blit-depth-window.md, "Design") is pinned
//! on a stand-in back end in tests/es3_blit_ds_window.rs; the renderbuffer
//! blits over this table in tests/es3_blit_ds_gc.rs (the rig here is its rig).
//!
//! The Vivante table has `depth_resolve` (`gc_depth_resolve`),
//! `stencil_resolve` (`gc_stencil_resolve`, since gc-ds-read) and, since
//! gc-ds-write, `ds_write` (`gc_ds_write`, ds_cache.rs `write_plane`)
//! (src/vivante/backend.rs). So src/gl/blit.rs copies depth and stencil to
//! and from the window on the CPU, per blit:
//!
//! - depth or stencil into the window from a renderbuffer (or depth from a
//!   depth texture): read through the resolves, written into the window's
//!   plane through `ds_write`, the window's top-down rows mirrored by the GL
//!   core (`PlaneDst::Window`);
//! - depth or stencil from the window into a renderbuffer: the window read
//!   through the resolves, the renderbuffer written through `ds_write`;
//! - depth from the window into a depth *texture*: the GL core writes the
//!   texels itself (no `ds_write` needed);
//! - window to window: GL_INVALID_OPERATION by ES 3.0.6 4.3.3 (the same
//!   buffer is read and written), whatever the entries;
//! - colour only to the window: unaffected, no error.
//!
//! Each shape is checked against the expected pixels of
//! tests/es3_blit_ds_window.rs's model, the window stored top-down
//! (`default_y_up` false: memory row r is GL row `WIN - 1 - r`) and y-up,
//! read back through the table's entries. Until gc-ds-write these were
//! `#[ignore]`d beside `..._is_refused_today` pins of the
//! GL_INVALID_OPERATION refusal (REFUSED_DEPTH_DST / REFUSED_STENCIL); the
//! pins are gone with the refusal. A depth compared after it went through the
//! D24S8 words may be one 24-bit step off (`assert_depth_eq`).
//!
//! The renderbuffer or texture (owned storage, `vivante::owned`) is
//! an owned SUPER_TILED D24S8 resource moved through the texel hooks, and is
//! filled and read in that storage (`clear_owned_rb`, `rb_depth`,
//! `rb_stencil`). The window is a surface the caller lends without EGL
//! (`gl_context_bind_surface`), whose depth and stencil are row-linear D24S8
//! storage the context owns (tests/gc_owned_lent_depth.rs); it is filled and
//! read there too (`clear_window`, `win_depth`, `win_stencil`), and the back
//! end keeps no plane of it.
//!
//! HOST-ONLY: API verdicts on the host back end, never pictures and not a
//! board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_blit_ds_window_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, write_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED_DEPTH,
    GLES_TEXBIND_OWNED_WINDOW_DEPTH, GLES_TEXFMT_D24S8, GLES_TEXFMT_R32F, GLES_TEXTYPE_2D,
};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D, glTexSubImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_depth_resolve, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The storage of the lent window's depth and stencil.
    window_depth: u64,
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// fresh context on a lent 64x64 surface; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let before: Vec<u64> = with_platform(|p| p.allocs.keys().copied().collect());
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        let mut lent = OsalGpuMem::ZERO;
        let heap = yakogl::backend::heap_base(yakogl::backend::GLES_HEAP_DATA);
        assert_eq!(p_gpu_alloc(heap, 64 * 64 * 4, 0, &mut lent), 0);
        assert_eq!(context::gl_context_bind_surface(&mut lent, 64, 64, yakogl::backend::GLES_SURF_RGBA8888, 1), 0);
        with_platform(|p| {
            let made: Vec<u64> = p.allocs.keys().copied().filter(|a| *a != lent.gpu && !before.contains(a)).collect();
            assert_eq!(made.len(), 1, "the window's depth and stencil: {made:x?}");
            p.window_depth = made[0];
        });
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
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

/* ---- the window and the sides ---------------------------------------------- */

/// The window's side: the lent surface's in `on_gc7000`.
const WIN: i32 = 64;
const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
/// Clears: (depth, stencil) of the window, of the blit source and of a
/// destination renderbuffer. Constants, so a blit shows only as which pixels
/// took the source's value (`model` below).
const WIN_CLEAR: (f32, i32) = (0.5, 0x33);
const SRC_CLEAR: (f32, i32) = (0.25, 0x5a);
const DST_CLEAR: (f32, i32) = (0.75, 0x11);

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn drain() {
    while err() != GL_NO_ERROR {}
}

/// Store the window bottom-up (`true`) or top-down (`false`).
fn window_y_up(up: bool) {
    let c = context::current().expect("a current context");
    assert_eq!((c.target_w, c.target_h), (WIN as u32, WIN as u32));
    c.default_y_up = up;
}

/// The id the back end keeps the window's depth and stencil under (the
/// formula of gl/draw.rs).
fn window_id() -> u32 {
    let c = context::current().expect("a current context");
    assert!(c.default_surface_valid, "the context has a window");
    0x8000_0000 | (c.default_surface.gpu >> 12) as u32
}

/// The memory row of the window's GL row `g` (the mirror is an involution).
fn mem_row(g: u32, y_up: bool) -> u32 {
    if y_up {
        g
    } else {
        WIN as u32 - 1 - g
    }
}

/// The owned storage of the window's depth and stencil, and the binding the
/// texel hooks reach it by.
fn window_bind() -> GlesTextureBind {
    let (gpu, cpu, size) = with_platform(|p| {
        let m = &p.allocs[&p.window_depth];
        (p.window_depth, m.as_ptr() as *const c_void, m.len() * 8)
    });
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_D24S8, WIN as u32, WIN as u32, 1, 1).expect("a layout");
    assert!(size >= l.bytes as usize, "the storage holds the window's layout");
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: gpu,
        cpu,
        width: WIN as u32,
        height: WIN as u32,
        bytes: size as u32,
        mip_levels: 1,
        owned: GLES_TEXBIND_OWNED_WINDOW_DEPTH,
        ..GlesTextureBind::ZERO
    }
}

/// The window's depth, memory order. The back end keeps no plane of it.
fn win_depth() -> Vec<f32> {
    assert!(try_depth(window_id(), WIN, WIN).is_none(), "the back end keeps no plane of the window");
    let mut v = vec![-1.0f32; (WIN * WIN) as usize];
    let r = whole(WIN, WIN, TexelAspect::Depth);
    // SAFETY: `WIN` rows of `WIN` floats; the rectangle is the level.
    unsafe { read_texels(&window_bind(), &r, v.as_mut_ptr() as *mut u8, WIN as u32 * 4) };
    v
}

/// The window's stencil, as [`win_depth`].
fn win_stencil() -> Vec<u8> {
    let mut v = vec![0xffu8; (WIN * WIN) as usize];
    let r = whole(WIN, WIN, TexelAspect::Stencil);
    // SAFETY: `WIN` rows of `WIN` bytes; the rectangle is the level.
    unsafe { read_texels(&window_bind(), &r, v.as_mut_ptr(), WIN as u32) };
    v
}

/// Clear the window's depth, stencil and colour to `WIN_CLEAR`. The depth
/// and stencil are written in their storage too: the host OSAL runs no GPU.
fn clear_window() {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_SCISSOR_TEST);
        glClearDepthf(WIN_CLEAR.0);
        glClearStencil(WIN_CLEAR.1);
        glClear(DEPTH | STENCIL | GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "clearing the window");
    fill(&window_bind(), WIN, WIN, WIN_CLEAR);
}

/// A `w` x `h` D24S8 renderbuffer at GL_DEPTH_STENCIL_ATTACHMENT of a new
/// framebuffer, cleared to `clear`: (framebuffer, renderbuffer).
fn ds_fbo(w: i32, h: i32, clear: (f32, i32)) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, w, h);
        assert_eq!(glGetError(), GL_NO_ERROR, "storage");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearDepthf(clear.0);
        glClearStencil(clear.1);
        glClear(DEPTH | STENCIL);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "clearing the renderbuffer");
    clear_owned_rb(rb, w, h, clear);
    (fb, rb)
}

/// A `w` x `h` D24S8 *texture* at GL_DEPTH_STENCIL_ATTACHMENT of a new
/// framebuffer, depth cleared to `depth`: (framebuffer, texture).
fn tex_fbo(w: i32, h: i32, depth: f32) -> (GLuint, GLuint) {
    let (mut fb, mut tex) = (0, 0);
    // SAFETY: room for one name each; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH24_STENCIL8 as GLint,
            w,
            h,
            0,
            GL_DEPTH_STENCIL,
            GL_UNSIGNED_INT_24_8,
            core::ptr::null(),
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "texture storage");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearDepthf(depth);
        glClear(DEPTH);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "clearing the texture");
    upload_depth(tex, w, h, depth);
    (fb, tex)
}

/// Give level 0 of D24S8 texture `tex` depth `depth`
/// (stencil 0) by a glTexSubImage2D: an owned depth texture is its own depth
/// surface, which the GPU clears in place, and the host OSAL runs no GPU, so
/// a glClear leaves its texels as they were here.
fn upload_depth(tex: GLuint, w: i32, h: i32, depth: f32) {
    let word = ((depth as f64 * 16_777_215.0).round() as u32) << 8;
    let px = vec![word; (w * h) as usize];
    // SAFETY: `px` holds `w` x `h` UNSIGNED_INT_24_8 texels; plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            w,
            h,
            GL_DEPTH_STENCIL,
            GL_UNSIGNED_INT_24_8,
            px.as_ptr() as *const c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "uploading the texture's depth");
}

/// A `w` x `h` RGBA8 renderbuffer in a new framebuffer, cleared to red.
fn colour_fbo(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "clearing the colour renderbuffer");
    (fb, rb)
}

fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

fn bind(read: GLuint, draw: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
    }
}

fn blit(s: [i32; 4], d: [i32; 4], mask: GLbitfield) {
    drain();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, GL_NEAREST) };
}

fn with_scissor(scissor: Option<[i32; 4]>, f: impl FnOnce()) {
    // SAFETY: plain GL calls.
    unsafe {
        if let Some([x, y, w, h]) = scissor {
            glEnable(GL_SCISSOR_TEST);
            glScissor(x, y, w, h);
        }
        f();
        glDisable(GL_SCISSOR_TEST);
    }
}

fn release(fbs: &[GLuint], texs: &[GLuint], rbs: &[GLuint]) {
    // SAFETY: names the test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(fbs.len() as i32, fbs.as_ptr());
        glDeleteTextures(texs.len() as i32, texs.as_ptr());
        glDeleteRenderbuffers(rbs.len() as i32, rbs.as_ptr());
    }
}

/// Depth plane `id` (`w` x `h`) through the table's `depth_resolve`; None
/// when the back end holds nothing under that id.
fn try_depth(id: u32, w: i32, h: i32) -> Option<Vec<f32>> {
    let mut v = vec![-1.0f32; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats.
    let r = unsafe { gc_depth_resolve(id, v.as_mut_ptr(), w as u32, h as u32, w as u32) };
    (r == 0).then_some(v)
}

/// The owned storage of depth or stencil renderbuffer `rb`:
/// one owned SUPER_TILED D24S8 level (`gl::framebuffer::rb_owned_layout`),
/// and the binding the texel hooks reach it by.
fn owned_rb(rb: GLuint) -> GlesTextureBind {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let r = c.renderbuffer_object(slot).expect("a renderbuffer");
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_D24S8, r.width, r.height, 1, 1).expect("an owned layout");
    assert!(!r.mem.cpu.is_null() && r.mem.size >= l.bytes as usize, "the renderbuffer holds its owned layout");
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: r.mem.gpu,
        cpu: r.mem.cpu as *const c_void,
        width: r.width,
        height: r.height,
        bytes: r.mem.size as u32,
        mip_levels: 1,
        owned: GLES_TEXBIND_OWNED_DEPTH,
        ..GlesTextureBind::ZERO
    }
}

fn whole(w: i32, h: i32, aspect: TexelAspect) -> TexelRect {
    TexelRect { level: 0, layer: 0, x: 0, y: 0, w: w as u32, h: h as u32, aspect }
}

/// Give renderbuffer `rb` the depth and stencil
/// `clear`: it is its own depth surface, which the GPU clears in place, and
/// the host OSAL runs no GPU, so a glClear leaves its words as they were
/// here.
fn clear_owned_rb(rb: GLuint, w: i32, h: i32, clear: (f32, i32)) {
    fill(&owned_rb(rb), w, h, clear);
}

/// Write the depth and stencil `clear` over the `w` x `h` level of `b`.
fn fill(b: &GlesTextureBind, w: i32, h: i32, clear: (f32, i32)) {
    let depth = vec![clear.0; (w * h) as usize];
    let stencil = vec![clear.1 as u8; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats, then of `w` bytes; the rectangle is the level.
    unsafe {
        write_texels(b, &whole(w, h, TexelAspect::Depth), depth.as_ptr() as *const u8, w as u32 * 4);
        write_texels(b, &whole(w, h, TexelAspect::Stencil), stencil.as_ptr(), w as u32);
    }
}

/// The depth of renderbuffer `rb`: of its owned storage.
fn rb_depth(rb: GLuint, w: i32, h: i32) -> Vec<f32> {
    assert!(try_depth(ds_id(rb), w, h).is_none(), "the back end keeps no plane of an owned renderbuffer");
    let mut v = vec![-1.0f32; (w * h) as usize];
    // SAFETY: `h` rows of `w` floats; the rectangle is the level.
    unsafe { read_texels(&owned_rb(rb), &whole(w, h, TexelAspect::Depth), v.as_mut_ptr() as *mut u8, w as u32 * 4) };
    v
}

/// The stencil of renderbuffer `rb`, as [`rb_depth`].
fn rb_stencil(rb: GLuint, w: i32, h: i32) -> Vec<u8> {
    let mut v = vec![0xffu8; (w * h) as usize];
    // SAFETY: `h` rows of `w` bytes; the rectangle is the level.
    unsafe { read_texels(&owned_rb(rb), &whole(w, h, TexelAspect::Stencil), v.as_mut_ptr(), w as u32) };
    v
}

/// A window plane (memory order) as GL rows.
fn window_gl_rows<T: Copy>(mem: &[T], y_up: bool) -> Vec<T> {
    (0..WIN as u32)
        .flat_map(|g| (0..WIN as u32).map(move |x| (x, g)))
        .map(|(x, g)| mem[(mem_row(g, y_up) * WIN as u32 + x) as usize])
        .collect()
}

/// The depth texels of level 0 of depth texture `tex`, GL row order, as
/// `read_texels` gives them from the owned SUPER_TILED D24S8 resource.
fn texture_depth(tex: GLuint, w: i32, h: i32) -> Vec<f32> {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_D24S8, t.width, t.height, 1, t.chain_levels)
        .expect("an owned depth texture's layout");
    assert!(l.is_super_tiled() && t.mem.size >= l.bytes as usize, "the texture holds its owned layout");
    let b = GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        width: t.width,
        height: t.height,
        bytes: t.mem.size as u32,
        mip_levels: t.chain_levels,
        owned: GLES_TEXBIND_OWNED_DEPTH,
        ..GlesTextureBind::ZERO
    };
    let r = TexelRect { level: 0, layer: 0, x: 0, y: 0, w: w as u32, h: h as u32, aspect: TexelAspect::Depth };
    let mut v = vec![-1.0f32; (w * h) as usize];
    // SAFETY: `v` holds `h` rows of `w` floats; `r` lies inside level 0.
    unsafe { read_texels(&b, &r, v.as_mut_ptr() as *mut u8, w as u32 * 4) };
    v
}

/* ---- the model (tests/es3_blit_ds_window.rs) -------------------------------- */

/// The source texel destination pixel `o` takes on one axis, or None when
/// its sample point is outside the source cut to `[0, n)`.
fn model_axis(o: i64, s0: i64, s1: i64, d0: i64, d1: i64, n: i64) -> Option<i64> {
    let p = s0 as f64 + (o as f64 + 0.5 - d0 as f64) * (s1 - s0) as f64 / (d1 - d0) as f64;
    let (lo, hi) = (s0.min(s1).max(0), s0.max(s1).min(n));
    let t = p.floor() as i64;
    (p >= lo as f64 && p < hi as f64).then_some(t)
}

/// The destination (GL row order, `dw` x `dh`) after the blit `s` -> `d` of
/// a `sw` x `sh` source whose every texel is `src`, into a destination that
/// held `keep` everywhere, with the scissor box `scissor` (None: off).
fn model(
    src: f32,
    (sw, sh): (u32, u32),
    keep: f32,
    (dw, dh): (u32, u32),
    s: [i32; 4],
    d: [i32; 4],
    scissor: Option<[i32; 4]>,
) -> Vec<f32> {
    let mut out = Vec::new();
    for y in 0..dh {
        for x in 0..dw {
            let (xi, yi) = (x as i64, y as i64);
            let in_dst = xi >= d[0].min(d[2]) as i64
                && xi < d[0].max(d[2]) as i64
                && yi >= d[1].min(d[3]) as i64
                && yi < d[1].max(d[3]) as i64;
            let in_scissor = scissor.is_none_or(|[sx, sy, w, h]| {
                xi >= sx as i64 && xi < (sx + w) as i64 && yi >= sy as i64 && yi < (sy + h) as i64
            });
            let hit = in_dst
                && in_scissor
                && model_axis(xi, s[0] as i64, s[2] as i64, d[0] as i64, d[2] as i64, sw as i64).is_some()
                && model_axis(yi, s[1] as i64, s[3] as i64, d[1] as i64, d[3] as i64, sh as i64).is_some();
            out.push(if hit { src } else { keep });
        }
    }
    out
}

/// One blit: the source rectangle, the destination rectangle, the scissor.
type Blit = ([i32; 4], [i32; 4], Option<[i32; 4]>);

/// The blits between a `sw` x `sh` image and the window: whole, scaled and
/// cut by the window's edge, flipped under a scissor box, and a
/// sub-rectangle. Every sample point of the destination rectangle cut to its
/// image is inside the source.
fn cases(sw: i32, sh: i32) -> Vec<Blit> {
    vec![
        ([0, 0, sw, sh], [0, 0, WIN, WIN], None),
        ([0, 0, sw, sh], [WIN - 6, WIN - 10, 12, 20], None),
        ([sw, 0, 0, sh], [0, 0, WIN, WIN], Some([11, 17, 20, 9])),
        ([1, 2, sw - 1, sh - 2], [5, 9, 30, 40], None),
    ]
}

/* ---- (a) what stays an error, and the table ---------------------------------- */

/// What is on the other side of the blit from the window.
#[derive(Clone, Copy, Debug)]
enum Other {
    Renderbuffer,
    Texture,
}

/// The window to the window is GL_INVALID_OPERATION by ES 3.0.6 4.3.3 (the
/// same buffer is read and written), for each of depth and stencil, whatever
/// the entries the table has. Must stay after the lift.
#[test]
fn the_window_to_the_window_is_an_error() {
    on_gc7000(|| {
        for y_up in [false, true] {
            window_y_up(y_up);
            clear_window();
            for mask in [DEPTH, STENCIL, DEPTH | STENCIL] {
                bind(0, 0);
                blit([0, 0, 32, 32], [32, 32, 64, 64], mask);
                assert_eq!(err(), GL_INVALID_OPERATION, "y_up {y_up}, mask {mask:#x}");
            }
            let want = vec![WIN_CLEAR.0; (WIN * WIN) as usize];
            assert_depth_eq("the window depth is untouched", &win_depth(), &want);
        }
    });
}

/// A colour-only blit into the window is not touched by any of this: no
/// error, and the window keeps the depth it had.
#[test]
fn a_colour_only_blit_to_the_window_works() {
    on_gc7000(|| {
        for y_up in [false, true] {
            window_y_up(y_up);
            clear_window();
            let before = win_depth();
            let (fb, rb) = colour_fbo(32, 32);
            bind(fb, 0);
            blit([0, 0, 32, 32], [0, 0, WIN, WIN], GL_COLOR_BUFFER_BIT);
            assert_eq!(err(), GL_NO_ERROR, "y_up {y_up}: colour into the window");
            assert_eq!(win_depth(), before, "y_up {y_up}: the window depth is untouched");
            release(&[fb], &[], &[rb]);
        }
    });
}

/// The three table entries the blits copy through are set; this is the line
/// gc-ds-write changed (`ds_write`).
#[test]
fn the_table_has_ds_write() {
    assert!(yakogl_backend_vivante.ds_write.is_some(), "ds_write (src/vivante/backend.rs gc_ds_write)");
    assert!(yakogl_backend_vivante.stencil_resolve.is_some(), "stencil_resolve (src/vivante/backend.rs)");
    assert!(yakogl_backend_vivante.depth_resolve.is_some(), "depth_resolve stays");
}

/* ---- (b) the copies: expected pixels from the model -------------------------- */

/// One D24 step: a depth written into the back end's D24S8 words comes back
/// as `unorm24_depth(depth_unorm24(d))`, which for 0.5 (`WIN_CLEAR`, exactly
/// half way between two steps) is 0.50000006 after the f32 rounding, past
/// half a step.
fn assert_depth_eq(what: &str, got: &[f32], want: &[f32]) {
    for (i, (g, e)) in got.iter().zip(want).enumerate() {
        assert!((g - e).abs() <= 1.0 / 16_777_215.0, "{what}: depth pixel {i}: {g} want {e}");
    }
}

fn as_bytes(v: Vec<f32>) -> Vec<u8> {
    v.into_iter().map(|b| b as u8).collect()
}

/// Blit `mask` from a 32x32 D24S8 renderbuffer (`SRC_CLEAR`) or depth
/// texture into the window (`WIN_CLEAR`), each of `cases`, the window
/// top-down and y-up: the window's storage (memory order, mirrored back to
/// GL rows) holds the model's picture.
fn check_into_window(mask: GLbitfield, other: Other) {
    on_gc7000(|| {
        let (fb, rb, tex) = match other {
            Other::Renderbuffer => {
                let (fb, rb) = ds_fbo(32, 32, SRC_CLEAR);
                (fb, rb, 0)
            }
            Other::Texture => {
                let (fb, tex) = tex_fbo(32, 32, SRC_CLEAR.0);
                (fb, 0, tex)
            }
        };
        for y_up in [false, true] {
            window_y_up(y_up);
            for (s, d, scissor) in cases(32, 32) {
                clear_window();
                bind(fb, 0);
                with_scissor(scissor, || blit(s, d, mask));
                let what = format!("{other:?}, y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
                assert_eq!(err(), GL_NO_ERROR, "{what}");
                let wh = (WIN as u32, WIN as u32);
                if mask & DEPTH != 0 {
                    let want = model(SRC_CLEAR.0, (32, 32), WIN_CLEAR.0, wh, s, d, scissor);
                    assert_depth_eq(&what, &window_gl_rows(&win_depth(), y_up), &want);
                }
                if mask & STENCIL != 0 {
                    let want = as_bytes(model(SRC_CLEAR.1 as f32, (32, 32), WIN_CLEAR.1 as f32, wh, s, d, scissor));
                    assert_eq!(window_gl_rows(&win_stencil(), y_up), want, "{what}: stencil");
                }
            }
        }
        release(&[fb], &[tex], &[rb]);
    });
}

#[test]
fn depth_from_a_renderbuffer_into_the_window_reads_back_the_source() {
    check_into_window(DEPTH, Other::Renderbuffer);
}

#[test]
fn depth_from_a_texture_into_the_window_reads_back_the_source() {
    check_into_window(DEPTH, Other::Texture);
}

#[test]
fn stencil_from_a_renderbuffer_into_the_window_reads_back_the_source() {
    check_into_window(STENCIL, Other::Renderbuffer);
}

#[test]
fn depth_and_stencil_from_a_renderbuffer_into_the_window_read_back_the_source() {
    check_into_window(DEPTH | STENCIL, Other::Renderbuffer);
}

/// Blit `mask` from the window (`WIN_CLEAR`) into a 64x64 D24S8 renderbuffer
/// or depth texture (`DST_CLEAR`), each of `cases`, the window top-down and
/// y-up: the destination (never mirrored) is the model's picture of the
/// window in GL rows.
fn check_from_window(mask: GLbitfield, other: Other) {
    on_gc7000(|| {
        let (fb, rb, tex) = match other {
            Other::Renderbuffer => {
                let (fb, rb) = ds_fbo(WIN, WIN, DST_CLEAR);
                (fb, rb, 0)
            }
            Other::Texture => {
                let (fb, tex) = tex_fbo(WIN, WIN, DST_CLEAR.0);
                (fb, 0, tex)
            }
        };
        for y_up in [false, true] {
            window_y_up(y_up);
            for (s, d, scissor) in cases(WIN, WIN) {
                clear_window();
                // SAFETY: plain GL calls on live names.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glClearDepthf(DST_CLEAR.0);
                    glClearStencil(DST_CLEAR.1);
                    glClear(DEPTH | STENCIL);
                }
                match other {
                    Other::Texture => upload_depth(tex, WIN, WIN, DST_CLEAR.0),
                    Other::Renderbuffer => clear_owned_rb(rb, WIN, WIN, DST_CLEAR),
                }
                bind(0, fb);
                with_scissor(scissor, || blit(s, d, mask));
                let what = format!("{other:?}, y_up {y_up}: {s:?} -> {d:?} scissor {scissor:?}");
                assert_eq!(err(), GL_NO_ERROR, "{what}");
                let wh = (WIN as u32, WIN as u32);
                if mask & DEPTH != 0 {
                    let want = model(WIN_CLEAR.0, wh, DST_CLEAR.0, wh, s, d, scissor);
                    let got = match other {
                        Other::Renderbuffer => rb_depth(rb, WIN, WIN),
                        Other::Texture => texture_depth(tex, WIN, WIN),
                    };
                    assert_depth_eq(&what, &got, &want);
                }
                if mask & STENCIL != 0 {
                    let want = as_bytes(model(WIN_CLEAR.1 as f32, wh, DST_CLEAR.1 as f32, wh, s, d, scissor));
                    assert_eq!(rb_stencil(rb, WIN, WIN), want, "{what}: stencil");
                }
            }
        }
        release(&[fb], &[tex], &[rb]);
    });
}

#[test]
fn depth_from_the_window_into_a_renderbuffer_reads_back_the_window() {
    check_from_window(DEPTH, Other::Renderbuffer);
}

/// Needs only the window path of the GL core (`depth_resolve` exists, the
/// texture is written by the GL core): passed before `ds_write` too.
#[test]
fn depth_from_the_window_into_a_texture_reads_back_the_window() {
    check_from_window(DEPTH, Other::Texture);
}

#[test]
fn stencil_from_the_window_into_a_renderbuffer_reads_back_the_window() {
    check_from_window(STENCIL, Other::Renderbuffer);
}

#[test]
fn depth_and_stencil_from_the_window_into_a_renderbuffer_read_back_the_window() {
    check_from_window(DEPTH | STENCIL, Other::Renderbuffer);
}
