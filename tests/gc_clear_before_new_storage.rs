// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: a pending glClear of a texture is drawn into the storage it was
//! issued for before an upload gives the texture new storage (issue #24,
//! plan #583 item clear-before-new-storage). glClear records the clear; it
//! used to stay pending across glTexImage2D / glCompressedTexImage2D, and the
//! next submit then drew it over the upload in the new storage (a compressed
//! image, no render target, reported GL_INVALID_FRAMEBUFFER_OPERATION for the
//! dropped clear instead).
//!
//! The same ordering for glEGLImageTargetTexture2DOES: the clear of the
//! texture's old storage must not reach the image's.
//!
//! Runs on the Vivante back end over a stand-in OSAL whose kicks write their
//! resolve-engine fills only when a fence is waited for, on host memory. A
//! freed allocation is kept, as the OSAL holds a block until its kick is done.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_before_new_storage
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
    freed: bool,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    done: i64,
    /// Kicks submitted and not waited for: (fence, stream).
    queued: Vec<(i64, Vec<u32>)>,
    /// Destination of every resolve-engine fill carried out.
    fills: Vec<u64>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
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
        p.allocs.insert(gpu, Alloc { mem, size, freed: false });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.get_mut(&m.gpu) {
        Some(a) if !a.freed => a.freed = true,
        _ if !m.impl_.is_null() => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
        _ => {}
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every register write of `words`, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(&v) = words.get(i + 1 + k) {
                        out.push((base + 4 * k as u32, v));
                    }
                }
                i += 1 + count;
                /* a LOAD_STATE of an even count is padded to 64 bits */
                if count.is_multiple_of(2) {
                    i += 1;
                }
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/// Carry out the resolve engine's fills of one stream: the whole window of
/// 32-bit pixels set to the fill value. Every fill here is of one colour and
/// of a whole image, so the tiling does not change which bytes are written.
fn run_fills(p: &mut Platform, words: &[u32]) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    for (r, v) in writes(words) {
        regs.insert(r, v);
        if r != GC_RS_KICKER {
            continue;
        }
        let get = |r: u32| regs.get(&r).copied().unwrap_or(0);
        if get(GC_RS_CLEAR_CONTROL) & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
            p.faults.push("a resolve-engine copy, not a fill".into());
            continue;
        }
        let window = get(GC_RS_WINDOW_SIZE);
        let bytes = (window & 0xffff) as usize * (window >> 16) as usize * 4;
        let dest = u64::from(get(rs_pipe_dest_addr(0)));
        let value = get(rs_fill_value(0));
        let Some((&base, a)) = p.allocs.range_mut(..=dest).next_back() else {
            p.faults.push(format!("a fill of 0x{dest:x}, which is no allocation"));
            continue;
        };
        let off = (dest - base) as usize;
        if off + bytes > a.size {
            p.faults.push(format!("a fill of {bytes} bytes at 0x{dest:x}, past its allocation"));
            continue;
        }
        // SAFETY: the allocation holds `size` bytes, checked above.
        let mem = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for px in mem[off..off + bytes].as_chunks_mut::<4>().0 {
            *px = value.to_le_bytes();
        }
        p.fills.push(dest);
    }
}

/// The stream is queued; nothing of it happens before a wait.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        p.fence += 1;
        p.queued.push((p.fence, words));
        p.fence
    })
}

/// The kicks up to `fence` write their texels now.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        while p.queued.first().is_some_and(|q| q.0 <= fence) {
            let (f, words) = p.queued.remove(0);
            run_fills(p, &words);
            p.done = f;
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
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

/// Run `case` on the Vivante back end with a current ES 3 context.
fn on_gc7000(case: impl FnOnce(EGLDisplay)) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: SERIAL is held; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    // SAFETY: plain EGL calls with live handles; the lists are EGL_NONE-terminated.
    let (dpy, s, c) = unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
        assert_eq!(n, 1, "a pbuffer config");
        let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
        assert!(!s.is_null(), "a pbuffer");
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let c = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        assert!(!c.is_null(), "a context");
        assert_eq!(eglMakeCurrent(dpy, s, s, c), 1, "eglMakeCurrent");
        (dpy, s, c)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy)));
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, c);
        eglDestroySurface(dpy, s);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.queued.clear();
        p.fills.clear();
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the stand-in: {faults:?}");
}

/* ---- GL ------------------------------------------------------------------------ */

const W: u32 = 64;
const H: u32 = 64;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.iter().filter(|(_, a)| !a.freed).map(|(&g, _)| g).collect())
}

/// The largest live allocation made since `before`: a texture's storage.
fn made_since(before: &[u64]) -> (u64, usize) {
    with_platform(|p| {
        p.allocs
            .iter()
            .filter(|(g, a)| !a.freed && !before.contains(g))
            .map(|(&g, a)| (g, a.size))
            .max_by_key(|a| a.1)
            .expect("new storage")
    })
}

fn bytes_at(gpu: u64) -> Vec<u8> {
    with_platform(|p| {
        let a = &p.allocs[&gpu];
        // SAFETY: the allocation holds `size` bytes.
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) }.to_vec()
    })
}

fn fills_into((gpu, size): (u64, usize), from: usize) -> usize {
    with_platform(|p| p.fills[from..].iter().filter(|&&d| d >= gpu && d < gpu + size as u64).count())
}

fn fill_count() -> usize {
    with_platform(|p| p.fills.len())
}

/// Opaque texels that name their place; none is the clear colour.
fn pattern(w: u32, h: u32) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, 0x5a, 0xff])).collect()
}

fn tex_image(w: u32, h: u32, data: Option<&[u8]>) {
    let p = data.map_or(core::ptr::null(), |d| d.as_ptr().cast());
    // SAFETY: `data` holds w x h RGBA8 texels.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, w as GLsizei, h as GLsizei, 0, GL_RGBA, GL_UNSIGNED_BYTE, p)
    };
    no_error("glTexImage2D");
}

/// A bound W x H RGBA8 texture attached to a bound framebuffer, everything
/// finished: (texture, framebuffer, storage).
fn attached() -> (GLuint, GLuint, (u64, usize)) {
    let before = live();
    let (mut t, mut f) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    tex_image(W, H, None);
    let store = made_since(&before);
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    finish();
    (t, f, store)
}

fn clear_red() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    no_error("glClear");
}

fn bind_fb(f: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, f) };
}

/// Clear, then a level 0 of another size with data: no submit after the
/// upload may fill the new storage.
fn upload_after_clear(bound: bool, flush: bool) {
    on_gc7000(|_| {
        let (_, f, old) = attached();
        let from = fill_count();
        clear_red();
        if flush {
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
        }
        if !bound {
            bind_fb(0);
        }
        let (w, h) = (2 * W, H);
        let data = pattern(w, h);
        let before = live();
        let at_upload = fill_count();
        tex_image(w, h, Some(&data));
        let new = made_since(&before);
        finish();
        assert_eq!(fills_into(new, at_upload), 0, "a clear reached the new storage");
        assert_ne!(fills_into(old, from), 0, "the clear went to the storage it was issued for");
        bind_fb(f);
        let mut got = vec![0u8; data.len()];
        // SAFETY: `got` holds w x h RGBA8 texels.
        unsafe { glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, got.as_mut_ptr().cast()) };
        no_error("glReadPixels");
        assert!(got == data, "the upload reads back");
    });
}

#[test]
fn an_upload_of_a_new_size_is_not_cleared_with_the_framebuffer_bound() {
    upload_after_clear(true, false);
}

#[test]
fn an_upload_of_a_new_size_is_not_cleared_with_the_framebuffer_unbound() {
    upload_after_clear(false, false);
}

#[test]
fn control_a_flushed_clear_leaves_the_upload_alone() {
    upload_after_clear(true, true);
    upload_after_clear(false, true);
}

/// The same with an ETC2 image larger than the old storage: it gets new
/// storage, is no render target, and the clear was drawn before it.
fn compressed_after_clear(bound: bool) {
    on_gc7000(|_| {
        let (_, _, old) = attached();
        let from = fill_count();
        clear_red();
        if !bound {
            bind_fb(0);
        }
        let side = 4 * W;
        let blocks: Vec<u8> = (0..(side / 4) * (side / 4) * 8).map(|i| (i % 251) as u8).collect();
        let before = live();
        let at_upload = fill_count();
        // SAFETY: `blocks` holds the image's ETC2 RGB blocks.
        unsafe {
            glCompressedTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_COMPRESSED_RGB8_ETC2,
                side as GLsizei,
                side as GLsizei,
                0,
                blocks.len() as GLsizei,
                blocks.as_ptr().cast(),
            );
        }
        no_error("glCompressedTexImage2D");
        let new = made_since(&before);
        finish();
        assert_eq!(fills_into(new, at_upload), 0, "a clear reached the new storage");
        assert_ne!(fills_into(old, from), 0, "the clear went to the storage it was issued for");
        assert!(bytes_at(new.0)[..blocks.len()] == blocks[..], "the blocks are in the storage");
    });
}

#[test]
fn a_compressed_image_follows_a_clear_with_the_framebuffer_bound() {
    compressed_after_clear(true);
}

#[test]
fn a_compressed_image_follows_a_clear_with_the_framebuffer_unbound() {
    compressed_after_clear(false);
}

/// glEGLImageTargetTexture2DOES gives the cleared texture an image's storage:
/// the clear was of the old one.
fn image_target_after_clear(bound: bool) {
    on_gc7000(|dpy| {
        /* the image's source: another texture, with data */
        let before = live();
        let mut src = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut src);
            glBindTexture(GL_TEXTURE_2D, src);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        }
        tex_image(W, H, Some(&pattern(W, H)));
        let source = made_since(&before);
        // SAFETY: plain EGL calls with the live current context.
        let img = unsafe {
            eglCreateImageKHR(
                dpy,
                eglGetCurrentContext(),
                EGL_GL_TEXTURE_2D as EGLenum,
                src as usize as EGLClientBuffer,
                core::ptr::null(),
            )
        };
        assert!(!img.is_null(), "an image");
        let (t, _, old) = attached();
        let held = bytes_at(source.0);
        let from = fill_count();
        clear_red();
        if !bound {
            bind_fb(0);
        }
        // SAFETY: plain GL calls with a live image.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, t);
            glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
        }
        no_error("glEGLImageTargetTexture2DOES");
        finish();
        assert_eq!(fills_into(source, from), 0, "a clear reached the image's storage");
        assert!(bytes_at(source.0) == held, "the image keeps its texels");
        assert_ne!(fills_into(old, from), 0, "the clear went to the storage it was issued for");
    });
}

#[test]
fn an_image_target_is_not_cleared_with_the_framebuffer_bound() {
    image_target_after_clear(true);
}

#[test]
fn an_image_target_is_not_cleared_with_the_framebuffer_unbound() {
    image_target_after_clear(false);
}
