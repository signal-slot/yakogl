// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: glFramebufferTextureLayer sends a pending glClear to the layer
//! the attachment point holds before it replaces it, as
//! glFramebufferTexture2D and glFramebufferRenderbuffer do (issue #24,
//! plan #583 item layer-attach-clear). It used to set the point directly, so
//! a loop that attaches and clears one layer at a time cleared only the last,
//! and it released nothing of what the point held.
//!
//! Each clear case runs beside a control with glFlush straight after the
//! clear, which must give the same texels.
//!
//! Runs on the Vivante back end over the stand-in OSAL of
//! tests/gc_clear_before_new_storage.rs: kicks write their resolve-engine
//! fills into host memory when a fence is waited for. The layers are read
//! from the texture's storage; every layer is of one value, and gray, green
//! and magenta read the same with red and blue exchanged.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_layer_attach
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
fn on_gc7000<R>(case: impl FnOnce() -> R) -> R {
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
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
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
        core::mem::take(&mut p.faults)
    });
    let r = match r {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e),
    };
    assert!(faults.is_empty(), "the stand-in: {faults:?}");
    r
}

/* ---- GL ------------------------------------------------------------------------ */

const W: GLsizei = 64;
const H: GLsizei = 64;
const LAYERS: usize = 2;
const GRAY: u32 = 0xff80_8080;
const GREEN: u32 = 0xff00_ff00;
const MAGENTA: u32 = 0xffff_00ff;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.iter().filter(|(_, a)| !a.freed).map(|(&g, _)| g).collect())
}

/// A two-layer W x H array texture and its storage (the largest allocation it
/// made): `GL_RGBA8` filled with gray, or `GL_DEPTH_COMPONENT24` as allocated.
fn array(format: GLenum) -> (GLuint, u64) {
    let before = live();
    let depth = format == GL_DEPTH_COMPONENT24;
    let (external, kind) = if depth { (GL_DEPTH_COMPONENT, GL_UNSIGNED_INT) } else { (GL_RGBA, GL_UNSIGNED_BYTE) };
    let gray: Vec<u8> = GRAY.to_le_bytes().repeat((W * H) as usize * LAYERS);
    let data = if depth { core::ptr::null() } else { gray.as_ptr().cast() };
    let mut t = 0;
    // SAFETY: `data` is null or holds the W x H x LAYERS RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D_ARRAY, t);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, format as GLint, W, H, LAYERS as GLsizei, 0, external, kind, data);
    }
    no_error("glTexImage3D");
    let store = with_platform(|p| {
        p.allocs
            .iter()
            .filter(|(g, a)| !a.freed && !before.contains(g))
            .max_by_key(|(_, a)| a.size)
            .map(|(&g, _)| g)
            .expect("storage")
    });
    (t, store)
}

/// The one word each layer of the storage holds. The layers lie one after
/// another from the start, W x H words each.
fn layers(store: u64) -> [u32; LAYERS] {
    with_platform(|p| {
        let a = &p.allocs[&store];
        // SAFETY: the allocation holds `size` bytes.
        let words = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, a.size / 4) };
        let layer = (W * H) as usize;
        core::array::from_fn(|i| {
            let l = &words[i * layer..][..layer];
            assert!(l.iter().all(|&w| w == l[0]), "layer {i} is not of one value");
            l[0]
        })
    })
}

fn attach(point: GLenum, texture: GLuint, layer: GLint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, point, texture, 0, layer) };
    no_error("glFramebufferTextureLayer");
}

/// A bound framebuffer holding layer 0 of `texture` at `point`, everything
/// finished.
fn framebuffer(point: GLenum, texture: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
    }
    attach(point, texture, 0);
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glFinish();
    }
    no_error("glFinish");
    f
}

fn clear_colour(rgb: [f32; 3], flush: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgb[0], rgb[1], rgb[2], 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        if flush {
            glFlush();
        }
    }
    no_error("glClear");
}

fn clear_depth(depth: f32, flush: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(depth);
        glClear(GL_DEPTH_BUFFER_BIT);
        if flush {
            glFlush();
        }
    }
    no_error("glClear");
}

const TO_GREEN: [f32; 3] = [0.0, 1.0, 0.0];
const TO_MAGENTA: [f32; 3] = [1.0, 0.0, 1.0];

/// glFinish, then the error it leaves and the layers.
fn finished(store: u64) -> (GLenum, [u32; LAYERS]) {
    // SAFETY: plain GL calls.
    let e = unsafe {
        glFinish();
        glGetError()
    };
    (e, layers(store))
}

/// Clear layer 0 green, attach layer 1 and, if `second`, clear it magenta.
fn colour_layers(second: bool, flush: bool) -> (GLenum, [u32; LAYERS]) {
    on_gc7000(|| {
        let (t, store) = array(GL_RGBA8);
        framebuffer(GL_COLOR_ATTACHMENT0, t);
        clear_colour(TO_GREEN, flush);
        attach(GL_COLOR_ATTACHMENT0, t, 1);
        if second {
            clear_colour(TO_MAGENTA, flush);
        }
        finished(store)
    })
}

#[test]
fn each_layer_keeps_its_own_clear() {
    let control = colour_layers(true, true);
    assert_eq!(control, (GL_NO_ERROR, [GREEN, MAGENTA]), "the control");
    assert_eq!(colour_layers(true, false), control);
}

#[test]
fn a_clear_does_not_follow_to_the_layer_attached_after_it() {
    let control = colour_layers(false, true);
    assert_eq!(control, (GL_NO_ERROR, [GREEN, GRAY]), "the control");
    assert_eq!(colour_layers(false, false), control);
}

#[test]
fn each_depth_layer_keeps_its_own_clear() {
    let run = |flush| {
        on_gc7000(|| {
            let (t, store) = array(GL_DEPTH_COMPONENT24);
            framebuffer(GL_DEPTH_ATTACHMENT, t);
            clear_depth(0.25, flush);
            attach(GL_DEPTH_ATTACHMENT, t, 1);
            clear_depth(0.75, flush);
            finished(store)
        })
    };
    let control = run(true);
    /* D24S8: depth in the upper 24 bits */
    assert_eq!(control, (GL_NO_ERROR, [0x4000_0000, 0xbfff_ff00]), "the control");
    assert_eq!(run(false), control);
}

#[test]
fn a_clear_reaches_the_layer_that_is_then_detached() {
    let run = |flush| {
        on_gc7000(|| {
            let (t, store) = array(GL_RGBA8);
            framebuffer(GL_COLOR_ATTACHMENT0, t);
            clear_colour(TO_GREEN, flush);
            attach(GL_COLOR_ATTACHMENT0, 0, 0);
            finished(store)
        })
    };
    let control = run(true);
    assert_eq!(control, (GL_NO_ERROR, [GREEN, GRAY]), "the control");
    assert_eq!(run(false), control);
}

/// A texture deleted while another framebuffer holds it stays until that
/// framebuffer lets go. The control lets go through
/// glFramebufferRenderbuffer.
#[test]
fn replacing_a_deleted_texture_frees_its_storage() {
    let run = |by_layer: bool| {
        on_gc7000(|| {
            let (t, store) = array(GL_RGBA8);
            let f = framebuffer(GL_COLOR_ATTACHMENT0, t);
            let (other, _) = array(GL_RGBA8);
            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteTextures(1, &t);
                glBindFramebuffer(GL_FRAMEBUFFER, f);
            }
            assert!(live().contains(&store), "the framebuffer holds the deleted texture");
            if by_layer {
                attach(GL_COLOR_ATTACHMENT0, other, 0);
            } else {
                let mut rb = 0;
                // SAFETY: plain GL calls.
                unsafe {
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W, H);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
                }
            }
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            no_error("the replacement");
            live().contains(&store)
        })
    };
    assert!(!run(false), "the control frees the storage");
    assert!(!run(true), "the storage stays allocated");
}
