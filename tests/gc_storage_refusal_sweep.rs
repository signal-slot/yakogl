// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (host only, not measured on a board): with any one allocation
//! refused, the storage of textures, renderbuffers, EGL surfaces and
//! EGLImages leaks nothing, frees nothing twice and keeps the old image
//! (issue #24).
//!
//! Each scenario is a short list of calls. It runs once to count what the
//! calls allocate, then once per allocation with that one refused.
//! `texture::alloc_image_storage` asks a second time after it waited for the
//! GPU; that request is refused with the first, as memory that never fits
//! would be. Every scenario runs with the GPU idle before each call, and with
//! a draw in the open frame, where the second request is made and a freed
//! block is held until the kick is done. Each run checks that
//!
//! - the call reports GL_OUT_OF_MEMORY or the EGL error, or succeeds;
//! - a call that failed keeps no block it got before the refusal;
//! - after a failure the texels from before it read back unchanged, or the
//!   texture or renderbuffer has no storage where the code's comment says so
//!   (ES 3.0 2.5: GL_OUT_OF_MEMORY leaves the state undefined);
//! - the same call then succeeds, and everything reads back as it should;
//! - after the last deletion and a glFinish the live blocks are those from
//!   before the scenario, and no block was freed that was not live.
//!
//! The stand-in GPU draws nothing. So a level that it would make
//! (glGenerateMipmap of RGBA8) and pixels that it would render are not read.
//!
//! The EGL surfaces are single-sampled, and with `test-knobs`, where EGL offers
//! that config, 4x as well. 4x renderbuffers are rendered into with `msaa-fbo`.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_storage_refusal_sweep
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use yakogl::backend::{gles_texfmt_bit, YakoglBackend, GLES_TEXFMT_R8, GLES_TEXFMT_RG8, TEST_EXTRA_SAMPLED};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL ------------------------------------------------ */

/// What a new block holds, and what a block holds once it is given back:
/// neither is a byte of any image here.
const FRESH: u64 = 0x5a5a_5a5a_5a5a_5a5a;
const GONE: u64 = 0xa5a5_a5a5_a5a5_a5a5;

#[derive(Default)]
struct Platform {
    /// Blocks the library holds, by GPU address.
    live: BTreeMap<u64, Box<[u64]>>,
    /// Freed blocks and the fence each waits for.
    held: Vec<(Box<[u64]>, i64)>,
    next: u64,
    frame_open: bool,
    submitted: i64,
    completed: i64,
    waits: u64,
    /// Requests are counted, and may be refused (inside a step).
    armed: bool,
    requests: usize,
    refuse: Option<usize>,
    /// The request refused.
    refused: Option<Request>,
    /// Until the next request, or the end of the step: the submits and waits
    /// before the refusal. The same request made right after more of them is
    /// the second one of `alloc_image_storage`.
    asked: Option<(i64, u64)>,
    refused_again: bool,
    /// Frees of what is not live: freed already, or never allocated.
    bad_frees: Vec<(u64, usize)>,
}

/// Heap, bytes and flags.
type Request = (u64, usize, u32);

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

impl Platform {
    fn refuses(&mut self, request: Request) -> bool {
        let work = (self.submitted, self.waits);
        if let Some(before) = self.asked.take() {
            self.refused_again = self.refused == Some(request) && before != work;
            return self.refused_again;
        }
        if !self.armed {
            return false;
        }
        self.requests += 1;
        if self.refuse != Some(self.requests - 1) {
            return false;
        }
        (self.refused, self.asked) = (Some(request), Some(work));
        true
    }

    fn drain(&mut self) {
        let completed = self.completed;
        let (done, held) = core::mem::take(&mut self.held).into_iter().partition(|&(_, f)| f <= completed);
        self.held = held;
        for (mut mem, _) in Vec::<(Box<[u64]>, i64)>::into_iter(done) {
            mem.fill(GONE);
            /* leaked: a stale address reads GONE, not another's memory */
            core::mem::forget(mem);
        }
    }
}

/// Host memory at a fresh GPU address of `heap`.
fn block(p: &mut Platform, heap: u64, phys: Option<u64>, size: usize) -> (Box<[u64]>, OsalGpuMem) {
    let mut mem = vec![FRESH; size.div_ceil(8)].into_boxed_slice();
    p.next += (size as u64).next_multiple_of(4096);
    let gpu = heap + p.next;
    let cpu = mem.as_mut_ptr() as *mut c_void;
    (mem, OsalGpuMem { cpu, gpu, phys: phys.unwrap_or(gpu), size, impl_: cpu })
}

unsafe extern "C" fn p_gpu_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.drain();
        if size == 0 {
            return -22;
        }
        if p.refuses((heap, size, flags)) {
            return -12;
        }
        let (mem, m) = block(p, heap, None, size);
        p.live.insert(m.gpu, mem);
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = m };
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a descriptor; it is cleared (the OSAL contract).
    let m = unsafe { core::mem::replace(&mut *mem, OsalGpuMem::ZERO) };
    /* an empty descriptor is a no-op (include/gles_osal.h, gpu_free) */
    if m.cpu.is_null() && m.gpu == 0 && m.size == 0 && m.impl_.is_null() {
        return 0;
    }
    with_platform(|p| {
        let fence = p.submitted + i64::from(p.frame_open);
        match p.live.remove(&m.gpu) {
            Some(b) => p.held.push((b, fence)),
            None => p.bad_frees.push((m.gpu, m.size)),
        }
        p.drain();
    });
    0
}

/// A window's pages: not pool memory, and the library never frees them.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let (mem, m) = with_platform(|p| block(p, heap, Some(phys), size));
    core::mem::forget(mem);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = m };
    0
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

/// A kick completes only when it is waited for.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: a u32 in-parameter of the size checked.
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.frame_open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

/// A display, so that EGL double-buffers a window.
unsafe extern "C" fn p_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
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
    present: Some(p_present),
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/* ---- the sweep --------------------------------------------------------- */

/// What a scenario works with.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
    /// A config of one sample and, where EGL offers it, one of four.
    cfg: Vec<EGLConfig>,
    /// The pbuffer that is current.
    main: EGLSurface,
    prog: GLuint,
    /// A texture no scenario touches; the draws sample it.
    other: GLuint,
    /// Leave a draw in the open frame before each step.
    open: bool,
}

/// Run `scenario` with no request refused, then with each one refused, with
/// the GPU idle before each step and with a frame open.
fn sweep(name: &str, scenario: impl Fn(&Rig)) {
    sweep_on(name, |_| (), scenario);
}

/// [`sweep`] on the GC7000's table as `change` leaves it.
fn sweep_on(name: &str, change: impl Fn(&mut YakoglBackend), scenario: impl Fn(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for open in [false, true] {
        let rig = bring_up(open, &change);
        let r = catch_unwind(AssertUnwindSafe(|| refuse_each(name, &rig, &scenario)));
        /* after a failure too: the next test starts from nothing */
        rig.tear_down();
        if let Err(e) = r {
            resume_unwind(e);
        }
        assert_eq!(live_blocks(), [], "{name}: the blocks left at shutdown (address, bytes)");
    }
}

fn refuse_each(name: &str, rig: &Rig, scenario: &impl Fn(&Rig)) {
    let run = |refuse: Option<usize>| {
        with_platform(|p| {
            (p.armed, p.requests, p.refuse) = (false, 0, refuse);
            (p.refused, p.asked, p.refused_again) = (None, None, false);
        });
        let r = catch_unwind(AssertUnwindSafe(|| {
            scenario(rig);
            rig.check_other();
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            no_error("the end");
        }));
        let (first, again, requests, bad) =
            with_platform(|p| (p.refused, p.refused_again, p.requests, core::mem::take(&mut p.bad_frees)));
        let request = match (refuse, first) {
            (None, _) => "nothing refused".to_string(),
            (Some(k), Some((_, bytes, _))) => format!("request {k} ({bytes} bytes) refused"),
            (Some(k), None) => format!("request {k} to be refused, and not made"),
        };
        let what = format!("{name}, {}, {request}", if rig.open { "a frame open" } else { "the GPU idle" });
        if let Err(e) = r {
            let text = e.downcast_ref::<String>().map(String::as_str);
            panic!("{what}: {}", text.or(e.downcast_ref::<&str>().copied()).unwrap_or("a panic"));
        }
        assert!(bad.is_empty(), "{what}: freed while not live (address, bytes): {bad:x?}");
        assert_eq!(first.is_some(), refuse.is_some(), "{what}");
        (what, requests, again)
    };
    /* what the first run leaves are the back end's and the GL core's
     * own buffers, kept for the next use */
    run(None);
    let kept = live_blocks();
    let (what, requests, _) = run(None);
    assert_eq!(live_blocks(), kept, "{what}: the blocks left (address, bytes)");
    assert!(requests > 0, "{what}: the scenario allocates");
    let mut again = false;
    for k in 0..requests {
        let (what, _, second) = run(Some(k));
        assert_eq!(live_blocks(), kept, "{what}: the blocks left (address, bytes)");
        again |= second;
    }
    assert_eq!(again, rig.open, "{name}: a second request is made, and refused, when a frame is open");
}

/// The addresses of the blocks the library holds now.
fn addresses() -> Vec<u64> {
    with_platform(|p| p.live.keys().copied().collect())
}

/// The library holds no block that is not in `before`.
fn nothing_new(what: &str, before: &[u64]) {
    let new: Vec<u64> = addresses().into_iter().filter(|a| !before.contains(a)).collect();
    assert!(new.is_empty(), "{what}: it failed and keeps the blocks at {new:x?}");
}

/// The live blocks, with everything freed back in the pool.
fn live_blocks() -> Vec<(u64, usize)> {
    with_platform(|p| {
        p.drain();
        assert!(p.held.is_empty(), "nothing is held once every kick is done");
        p.live.iter().map(|(&gpu, b)| (gpu, b.len() * 8)).collect()
    })
}

fn bring_up(open: bool, change: impl Fn(&mut YakoglBackend)) -> Rig {
    with_platform(|p| {
        /* left by a test that failed; leaked, as statics may name them */
        core::mem::take(&mut p.live).into_values().for_each(core::mem::forget);
        core::mem::take(&mut p.held).into_iter().for_each(|(b, _)| core::mem::forget(b));
        *p = Platform { next: p.next, ..Platform::default() };
    });
    // SAFETY: the sweep holds SERIAL; the tables are statics; plain EGL calls
    // with EGL_NONE-terminated lists.
    unsafe {
        osal_set_ops(&OSAL);
        let mut table = core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante);
        change(&mut table);
        yakogl::backend::g_backend = Box::leak(Box::new(table));
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        /* the 4x config is offered only with this knob */
        #[cfg(feature = "test-knobs")]
        yakogl::vivante::backend::gc_debug_set_msaa(1);
        let samples: &[EGLint] = if cfg!(feature = "test-knobs") { &[0, 4] } else { &[0] };
        let config = |&samples: &EGLint| {
            let want = [EGL_RED_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_SAMPLES, samples, EGL_NONE];
            let (mut cfg, mut n): (EGLConfig, EGLint) = (core::ptr::null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
            assert_eq!(n, 1, "a config of {samples} samples");
            cfg
        };
        let cfg: Vec<EGLConfig> = samples.iter().map(config).collect();
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg[0], core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let main = pbuffer(dpy, cfg[0], 16, 16);
        assert!(!main.is_null(), "a pbuffer: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, main, main, ctx), 1);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        let prog = program();
        let other = texture(GL_TEXTURE_2D);
        image(GL_TEXTURE_2D, 0, GL_RGBA8, 16, 16, OTHER);
        no_error("bring-up");
        Rig { dpy, ctx, cfg, main, prog, other, open }
    }
}

impl Rig {
    fn tear_down(self) {
        // SAFETY: a live display; eglTerminate frees the context and surface.
        unsafe { eglTerminate(self.dpy) };
        yakogl::vivante::backend::gc_shutdown();
        TEST_EXTRA_SAMPLED.store(0, Ordering::Relaxed);
    }

    /// A draw that samples 2D texture `t`, left in the open frame, or
    /// finished when the sweep runs with the GPU idle.
    fn work(&self, t: GLuint) {
        static POS: [f32; 16] = [-1., -1., 0., 1., -1., 1., 0., 1., 1., -1., 0., 1., 1., 1., 0., 1.];
        let (mut bound, mut fb) = (0, 0);
        // SAFETY: plain GL calls; POS is a static; room for one name each.
        unsafe {
            glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut bound);
            glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
            glBindTexture(GL_TEXTURE_2D, t);
            glViewport(0, 0, 16, 16);
            glUseProgram(self.prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr().cast());
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glBindTexture(GL_TEXTURE_2D, bound as GLuint);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb as GLuint);
            if !self.open {
                glFinish();
            }
        }
        no_error("a draw");
        assert_eq!(with_platform(|p| p.frame_open), self.open, "the draw is in the open frame");
    }

    /// `call` may have its allocations refused. Returns whether it failed:
    /// the error then is GL_OUT_OF_MEMORY, and a request was refused in it.
    fn refusable(&self, what: &str, call: impl FnOnce()) -> bool {
        let before = with_platform(|p| {
            p.armed = true;
            p.refused.is_some()
        });
        call();
        let refused = with_platform(|p| {
            (p.armed, p.asked) = (false, None);
            p.refused.is_some() && !before
        });
        // SAFETY: a plain GL call.
        let e = unsafe { glGetError() };
        assert!(e == GL_NO_ERROR || (e == GL_OUT_OF_MEMORY && refused), "{what}: 0x{e:x}, refused {refused}");
        e != GL_NO_ERROR
    }

    /// The GL call `call`, with a draw before it that samples a texture of
    /// its own. When it fails, `failed` checks what it left, and the same
    /// call then succeeds.
    fn step(&self, what: &str, call: impl Fn(), failed: impl FnOnce()) {
        self.work(self.other);
        self.step_after(what, call, failed);
    }

    /// [`Rig::step`] with the caller's own work before it.
    fn step_after(&self, what: &str, call: impl Fn(), failed: impl FnOnce()) {
        let blocks = addresses();
        if self.refusable(what, &call) {
            nothing_new(what, &blocks);
            failed();
            self.check_other();
            call();
            no_error(&format!("{what}, called again"));
        }
    }

    /// The EGL call `call` for a handle: null, with EGL_BAD_ALLOC, only when
    /// a request was refused in it, and the same call then succeeds.
    fn handle(&self, what: &str, call: impl Fn() -> *mut c_void, failed: impl FnOnce()) -> *mut c_void {
        self.work(self.other);
        let (before, blocks) = (with_platform(|p| p.refused.is_some()), addresses());
        let mut h = core::ptr::null_mut();
        assert!(!self.refusable(what, || h = call()), "{what}: a GL error");
        if h.is_null() {
            assert_eq!(egl_error(), EGL_BAD_ALLOC, "{what}");
            assert!(with_platform(|p| p.refused.is_some()) && !before, "{what}: failed with nothing refused");
            nothing_new(what, &blocks);
            failed();
            self.check_other();
            h = call();
            assert!(!h.is_null(), "{what}, called again: 0x{:x}", egl_error());
        }
        assert_eq!(egl_error(), EGL_SUCCESS, "{what}");
        h
    }

    fn check_other(&self) {
        check_2d("the texture no call names", self.other, 0, 16, 16, OTHER);
    }

    fn current(&self, s: EGLSurface) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, self.ctx) }, 1, "eglMakeCurrent: 0x{:x}", egl_error());
    }
}

fn egl_error() -> EGLint {
    // SAFETY: a plain EGL call.
    unsafe { eglGetError() }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn pbuffer(dpy: EGLDisplay, cfg: EGLConfig, w: EGLint, h: EGLint) -> EGLSurface {
    let list = [EGL_WIDTH, w, EGL_HEIGHT, h, EGL_NONE];
    // SAFETY: an EGL_NONE-terminated list.
    unsafe { eglCreatePbufferSurface(dpy, cfg, list.as_ptr()) }
}

fn program() -> GLuint {
    let stage = |ty, text: &str| {
        let src = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [src.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        }
    };
    let vs = "#version 300 es\nin highp vec4 a_position;\nvoid main() {\n  gl_Position = a_position;\n}\n";
    let fs = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\n\
              void main() {\n  o = texture(s, vec2(0.5));\n}\n";
    let (v, f) = (stage(GL_VERTEX_SHADER, vs), stage(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/* ---- images ------------------------------------------------------------ */

/// The seed of the texture no scenario touches.
const OTHER: u32 = 99;

/// Texel (x, y) of image `seed`: each channel 0 or 255, so that every format
/// holds it, and one colour for each 2 x 2 block, so that the next level of
/// an image of even sides is known ([`half`]).
fn texel(seed: u32, x: u32, y: u32) -> [u8; 4] {
    let h = (x / 2 + 31 * (y / 2) + 1009 * (seed + 1)).wrapping_mul(0x9e37_79b1);
    let bit = |n: u32| if h >> n & 1 != 0 { 255 } else { 0 };
    [bit(29), bit(27), bit(25), 255]
}

/// The RGBA rows of image `seed`, `w` x `h`.
fn rgba(seed: u32, w: GLsizei, h: GLsizei) -> Vec<[u8; 4]> {
    (0..h as u32).flat_map(|y| (0..w as u32).map(move |x| texel(seed, x, y))).collect()
}

/// The level after image `seed`, a `w` x `h` one.
fn half(seed: u32, w: GLsizei, h: GLsizei) -> Vec<[u8; 4]> {
    (0..h as u32 / 2).flat_map(|y| (0..w as u32 / 2).map(move |x| texel(seed, 2 * x, 2 * y))).collect()
}

/// The format and type of an upload to `internal`, and its bytes of image
/// `seed`.
fn upload(internal: GLenum, seed: u32, w: GLsizei, h: GLsizei) -> (GLenum, GLenum, Vec<u8>) {
    let px = rgba(seed, w, h);
    match internal {
        GL_RGBA8 | GL_SRGB8_ALPHA8 => (GL_RGBA, GL_UNSIGNED_BYTE, px.concat()),
        GL_RG8 => (GL_RG, GL_UNSIGNED_BYTE, px.iter().flat_map(|p| [p[0], p[1]]).collect()),
        GL_R8 => (GL_RED, GL_UNSIGNED_BYTE, px.iter().map(|p| p[0]).collect()),
        _ => unreachable!("no such upload here"),
    }
}

/// What an image of `internal` uploaded from `px` reads back as.
fn held(internal: GLenum, px: &[[u8; 4]]) -> Vec<[u8; 4]> {
    let keep = match internal {
        GL_R8 => 1,
        GL_RG8 => 2,
        _ => 3,
    };
    px.iter().map(|p| core::array::from_fn(|i| if i < keep || i == 3 { p[i] } else { 0 })).collect()
}

/// A new texture bound to `target`, sampled at level 0 alone.
fn texture(target: GLenum) -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    no_error("a texture");
    t
}

/// glTexImage2D of image `seed`.
fn image(target: GLenum, level: GLint, internal: GLenum, w: GLsizei, h: GLsizei, seed: u32) {
    let (format, type_, px) = upload(internal, seed, w, h);
    // SAFETY: `px` holds the image.
    unsafe { glTexImage2D(target, level, internal as GLint, w, h, 0, format, type_, px.as_ptr().cast()) };
}

/// The bytes of `d` layers, image `seed + k` in layer `k`.
fn layers(internal: GLenum, seed: u32, w: GLsizei, h: GLsizei, d: GLsizei) -> (GLenum, GLenum, Vec<u8>) {
    let (format, type_, _) = upload(internal, seed, 1, 1);
    (format, type_, (0..d as u32).flat_map(|k| upload(internal, seed + k, w, h).2).collect())
}

/// glTexImage3D of [`layers`].
fn image_3d(target: GLenum, level: GLint, internal: GLenum, (w, h, d): (GLsizei, GLsizei, GLsizei), seed: u32) {
    let (format, type_, px) = layers(internal, seed, w, h, d);
    // SAFETY: `px` holds the image.
    unsafe { glTexImage3D(target, level, internal as GLint, w, h, d, 0, format, type_, px.as_ptr().cast()) };
}

/// Run `f` with a framebuffer of its own bound that has what `attach` puts
/// at colour attachment 0; the one bound before is bound again after it.
fn attached<R>(attach: impl FnOnce(), f: impl FnOnce() -> R) -> R {
    let (mut fb, mut before) = (0, 0);
    // SAFETY: plain GL calls; one name and one value.
    unsafe {
        glGetIntegerv(GL_FRAMEBUFFER_BINDING, &mut before);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        attach();
        let r = f();
        glBindFramebuffer(GL_FRAMEBUFFER, before as GLuint);
        glDeleteFramebuffers(1, &fb);
        r
    }
}

fn status() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// The `w` x `h` pixels of what `attach` attaches are `want`.
fn check(what: &str, attach: impl FnOnce(), w: GLsizei, h: GLsizei, want: &[[u8; 4]]) {
    let mut got = vec![[0x33u8; 4]; (w * h) as usize];
    attached(attach, || {
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{what}: the framebuffer that reads it");
        // SAFETY: `got` has room for the pixels.
        unsafe { glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, got.as_mut_ptr().cast()) };
    });
    no_error(what);
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        let (x, y) = (i % w as usize, i / w as usize);
        panic!("{what}: pixel ({x}, {y}) is {:02x?}, not {:02x?}", got[i], want[i]);
    }
}

fn attach_2d(target: GLenum, t: GLuint, level: GLint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, t, level) };
}

fn attach_layer(t: GLuint, level: GLint, layer: GLint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, level, layer) };
}

fn attach_rb(point: GLenum, r: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, r) };
}

/// Level `level` of 2D texture `t` holds image `seed`.
fn check_2d(what: &str, t: GLuint, level: GLint, w: GLsizei, h: GLsizei, seed: u32) {
    let what = format!("{what}, level {level}");
    check(&what, || attach_2d(GL_TEXTURE_2D, t, level), w, h, &rgba(seed, w, h));
}

/// The layers of level `level` of `t` hold [`layers`] of `seed`.
fn check_3d(what: &str, t: GLuint, level: GLint, (w, h, d): (GLsizei, GLsizei, GLsizei), seed: u32) {
    for k in 0..d {
        let what = format!("{what}, level {level}, layer {k}");
        check(&what, || attach_layer(t, level, k), w, h, &rgba(seed + k as u32, w, h));
    }
}

/// What `attach` attaches has no storage.
fn no_storage(what: &str, attach: impl FnOnce()) {
    let s = attached(attach, status);
    assert_eq!(s, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "{what}: it has no storage");
    no_error(what);
}

fn delete(t: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &t) };
    no_error("glDeleteTextures");
}

fn faces() -> impl Iterator<Item = (u32, GLenum)> {
    (0..6).map(|f| (f, GL_TEXTURE_CUBE_MAP_POSITIVE_X + f))
}

/* ---- the scenarios ----------------------------------------------------- */

/// A chain uploaded from level 0 up: a power of two, whose storage is made
/// with level 0, and another size, whose chain is laid out at level 1. And a
/// chain whose level 1 comes before a level 0 of another shape.
#[test]
fn a_texture_with_a_chain() {
    sweep("glTexImage2D with a chain", |rig| {
        for (w, h) in [(16, 16), (24, 20)] {
            let t = texture(GL_TEXTURE_2D);
            let size = |l: GLint| ((w >> l).max(1), (h >> l).max(1));
            let all = |n: GLint| {
                for l in 0..n {
                    check_2d("a level uploaded before", t, l, size(l).0, size(l).1, l as u32);
                }
            };
            for l in 0..5 {
                let upload = || image(GL_TEXTURE_2D, l, GL_RGBA8, size(l).0, size(l).1, l as u32);
                let failed = || match l {
                    /* `NewStorage::Alloc`: no storage */
                    0 => no_storage("glTexImage2D", || attach_2d(GL_TEXTURE_2D, t, 0)),
                    _ => all(l),
                };
                rig.work(if l > 0 { t } else { rig.other });
                rig.step_after(&format!("level {l} of {w}x{h}"), upload, failed);
            }
            all(5);
            rig.work(t);
            delete(t);
        }
        let t = texture(GL_TEXTURE_2D);
        rig.step("level 1 first", || image(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 8, 1), || ());
        /* a refusal keeps level 1; it is read once level 0 is there */
        rig.step("level 0 of 17x17", || image(GL_TEXTURE_2D, 0, GL_RGBA8, 17, 17, 0), || ());
        check_2d("level 0 of 17x17", t, 0, 17, 17, 0);
        check_2d("the level uploaded before level 0", t, 1, 8, 8, 1);
        rig.work(t);
        delete(t);
    });
}

/// A level 0 of another size, and of the same size while a draw samples it.
#[test]
fn a_texture_redefined() {
    sweep("glTexImage2D with another size", |rig| {
        let t = texture(GL_TEXTURE_2D);
        for (k, (w, h)) in [(16, 16), (40, 12), (40, 12), (8, 8)].into_iter().enumerate() {
            rig.work(if k > 0 { t } else { rig.other });
            /* `NewStorage::Alloc`: the old storage is released first, and a
             * refusal leaves the texture without */
            rig.step_after(
                &format!("definition {k}"),
                || image(GL_TEXTURE_2D, 0, GL_RGBA8, w, h, k as u32),
                || no_storage("a redefinition", || attach_2d(GL_TEXTURE_2D, t, 0)),
            );
            check_2d("the redefined texture", t, 0, w, h, k as u32);
        }
        rig.work(t);
        delete(t);
    });
}

#[test]
fn a_cube_and_a_2d_array() {
    sweep("a cube and a 2D array", |rig| {
        let cube = texture(GL_TEXTURE_CUBE_MAP);
        let (size, seed) = (|l: GLint| 12 >> l, |l: GLint, f: u32| 10 * l as u32 + f);
        let held = |l: GLint, n: u32| {
            for (f, face) in faces().take(n as usize) {
                let what = format!("face {f}, level {l}");
                let want = rgba(seed(l, f), size(l), size(l));
                check(&what, || attach_2d(face, cube, l), size(l), size(l), &want);
            }
        };
        for l in 0..2 {
            for (f, face) in faces() {
                let failed = || match (l, f) {
                    (0, 0) => no_storage("the first face", || attach_2d(face, cube, 0)),
                    (0, _) => held(0, f),
                    _ => {
                        held(0, 6);
                        held(1, f);
                    }
                };
                rig.step(
                    &format!("face {f}, level {l}"),
                    || image(face, l, GL_RGBA8, size(l), size(l), seed(l, f)),
                    failed,
                );
            }
        }
        held(0, 6);
        held(1, 6);

        for target in [GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D] {
            let t = texture(target);
            let one = if target == GL_TEXTURE_3D { (10, 6, 2) } else { (10, 6, 4) };
            rig.step(
                "glTexImage3D",
                || image_3d(target, 0, GL_RGBA8, (20, 12, 4), 20),
                || no_storage("glTexImage3D", || attach_layer(t, 0, 0)),
            );
            rig.step(
                "glTexImage3D of level 1",
                || image_3d(target, 1, GL_RGBA8, one, 30),
                || check_3d("level 1 refused", t, 0, (20, 12, 4), 20),
            );
            check_3d("glTexImage3D", t, 0, (20, 12, 4), 20);
            check_3d("glTexImage3D", t, 1, one, 30);
            rig.step(
                "glTexImage3D with another size",
                || image_3d(target, 0, GL_RGBA8, (8, 8, 3), 40),
                || no_storage("glTexImage3D with another size", || attach_layer(t, 0, 0)),
            );
            check_3d("glTexImage3D with another size", t, 0, (8, 8, 3), 40);
            rig.work(rig.other);
            delete(t);
        }
        delete(cube);
    });
}

#[test]
fn immutable_arrays() {
    sweep("glTexStorage3D", |rig| {
        for target in [GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D] {
            let t = texture(target);
            let immutable = || {
                let mut v = 0;
                // SAFETY: room for one value.
                unsafe { glGetTexParameteriv(target, GL_TEXTURE_IMMUTABLE_FORMAT, &mut v) };
                v
            };
            rig.step(
                "glTexStorage3D",
                // SAFETY: a plain GL call.
                || unsafe { glTexStorage3D(target, 3, GL_RGBA8, 20, 12, 4) },
                || {
                    assert_eq!(immutable(), 0, "a refused glTexStorage3D is not immutable");
                    no_storage("glTexStorage3D", || attach_layer(t, 0, 0));
                },
            );
            assert_eq!(immutable(), 1);
            let size = |l: GLint| (20 >> l, 12 >> l, if target == GL_TEXTURE_3D { 4 >> l } else { 4 });
            for l in 0..3 {
                let (w, h, d) = size(l);
                let (format, type_, px) = layers(GL_RGBA8, 10 * l as u32, w, h, d);
                let sub = || {
                    // SAFETY: `px` holds the image.
                    unsafe { glTexSubImage3D(target, l, 0, 0, 0, w, h, d, format, type_, px.as_ptr().cast()) }
                };
                let failed = || (0..l).for_each(|k| check_3d("a level before", t, k, size(k), 10 * k as u32));
                rig.step("glTexSubImage3D", sub, failed);
            }
            (0..3).for_each(|k| check_3d("glTexStorage3D", t, k, size(k), 10 * k as u32));
            rig.work(rig.other);
            delete(t);
        }
    });
}

/// Sizes that are no power of two: glGenerateMipmap lays their chain out.
/// The CPU filters SRGB8_ALPHA8, whose level 1 is read; RGBA8 is the GPU's.
#[test]
fn a_generated_chain() {
    sweep("glGenerateMipmap", |rig| {
        for internal in [GL_RGBA8, GL_SRGB8_ALPHA8] {
            for target in [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D] {
                let what = format!("format 0x{internal:x}, target 0x{target:x}");
                let t = texture(target);
                let (w, h, count) = match target {
                    GL_TEXTURE_2D => (20, 12, 1),
                    GL_TEXTURE_CUBE_MAP => (12, 12, 6),
                    _ => (20, 12, 3),
                };
                match target {
                    GL_TEXTURE_2D => image(target, 0, internal, w, h, 0),
                    GL_TEXTURE_CUBE_MAP => faces().for_each(|(f, face)| image(face, 0, internal, w, h, f)),
                    _ => image_3d(target, 0, internal, (w, h, 3), 0),
                }
                no_error(&what);
                /* (the layer and its seed are the same number) */
                let attach = |l: GLint, k: u32| match target {
                    GL_TEXTURE_2D => attach_2d(target, t, l),
                    GL_TEXTURE_CUBE_MAP => attach_2d(GL_TEXTURE_CUBE_MAP_POSITIVE_X + k, t, l),
                    _ => attach_layer(t, l, k as GLint),
                };
                let base = || {
                    for k in 0..count {
                        check(&format!("{what}, level 0, layer {k}"), || attach(0, k), w, h, &rgba(k, w, h));
                    }
                };
                rig.work(if target == GL_TEXTURE_2D { t } else { rig.other });
                // SAFETY: a plain GL call.
                rig.step_after(&what, || unsafe { glGenerateMipmap(target) }, base);
                base();
                if internal == GL_SRGB8_ALPHA8 && target != GL_TEXTURE_3D {
                    for k in 0..count {
                        let what = format!("{what}, level 1, layer {k}");
                        check(&what, || attach(1, k), w / 2, h / 2, &half(k, w, h));
                    }
                }
                rig.work(rig.other);
                delete(t);
            }
        }
    });
}

/// A GL_R8 or GL_RG8 texture that becomes a colour attachment moves to RGBA8
/// storage. Refused, it keeps its narrow storage, which no attachment takes.
/// The GC7000's own table holds both formats as RGBA8 from the start; this one
/// holds them narrow, as in `tests/gc_tiled_storage_widen.rs`.
#[test]
fn a_texture_widened_for_rendering() {
    let narrow = |t: &mut YakoglBackend| {
        t.mip_level_align = 0;
        let formats = gles_texfmt_bit(GLES_TEXFMT_R8) | gles_texfmt_bit(GLES_TEXFMT_RG8);
        TEST_EXTRA_SAMPLED.store(formats, Ordering::Relaxed);
    };
    sweep_on("widening for rendering", narrow, |rig| {
        for internal in [GL_R8, GL_RG8] {
            let want = |seed: u32, w, h| held(internal, &rgba(seed, w, h));
            let t = texture(GL_TEXTURE_2D);
            image(GL_TEXTURE_2D, 0, internal, 16, 16, 0);
            image(GL_TEXTURE_2D, 1, internal, 8, 8, 1);
            no_error("a narrow texture");
            let levels = || {
                check("a widened texture", || attach_2d(GL_TEXTURE_2D, t, 0), 16, 16, &want(0, 16, 16));
                check("a widened level 1", || attach_2d(GL_TEXTURE_2D, t, 1), 8, 8, &want(1, 8, 8));
            };
            rig.work(t);
            attached(
                || (),
                || {
                    rig.step_after(
                        "glFramebufferTexture2D",
                        || attach_2d(GL_TEXTURE_2D, t, 0),
                        || assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "narrow storage"),
                    );
                    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
                },
            );
            levels();
            rig.work(t);
            delete(t);

            /* left out, a defect: eglCreateImage of a narrow texture whose
             * widening is refused is EGL_BAD_PARAMETER, not EGL_BAD_ALLOC
             * (`image_of_texture` does not look at what `widen_for_render`
             * answers). The step would be `Rig::handle` of eglCreateImage
             * with a new `internal` texture here */

            let t = texture(GL_TEXTURE_2D_ARRAY);
            image_3d(GL_TEXTURE_2D_ARRAY, 0, internal, (16, 8, 3), 0);
            no_error("a narrow array");
            rig.work(rig.other);
            attached(|| (), || rig.step_after("glFramebufferTextureLayer", || attach_layer(t, 0, 1), || ()));
            for k in 0..3 {
                let what = format!("a widened array, layer {k}");
                check(&what, || attach_layer(t, 0, k), 16, 8, &want(k as u32, 16, 8));
            }
            delete(t);
        }
    });
}

/// Colour, and depth with stencil, defined twice. A refusal leaves the
/// renderbuffer without storage ("as a refused allocation leaves",
/// `renderbuffer_storage`).
#[test]
fn renderbuffers() {
    sweep("glRenderbufferStorage", |rig| define_renderbuffers(rig, 0));
}

/// A request of one sample, on the GC7000's own table (which stores one, or
/// four with `msaa-fbo`), and of four, on a table that always has them.
#[test]
fn multisampled_renderbuffers() {
    let four = |t: &mut YakoglBackend| t.max_samples = 4;
    sweep("glRenderbufferStorageMultisample of 1", |rig| define_renderbuffers(rig, 1));
    sweep_on("glRenderbufferStorageMultisample of 4", four, |rig| define_renderbuffers(rig, 4));
}

fn define_renderbuffers(rig: &Rig, samples: GLsizei) {
    let depth = (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT);
    for (internal, point) in
        [(GL_RGBA8, GL_COLOR_ATTACHMENT0), (GL_R8, GL_COLOR_ATTACHMENT0), (GL_RGBA16F, GL_COLOR_ATTACHMENT0), depth]
    {
        let mut r = 0;
        // SAFETY: room for one name.
        unsafe {
            glGenRenderbuffers(1, &mut r);
            glBindRenderbuffer(GL_RENDERBUFFER, r);
        }
        for (w, h) in [(16, 16), (36, 20)] {
            let what = format!("format 0x{internal:x}, {w}x{h}");
            let storage = || {
                // SAFETY: plain GL calls.
                unsafe {
                    if samples == 0 {
                        glRenderbufferStorage(GL_RENDERBUFFER, internal, w, h);
                    } else {
                        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, internal, w, h);
                    }
                }
            };
            rig.step(&what, storage, || no_storage(&what, || attach_rb(point, r)));
            if internal == GL_RGBA8 && samples == 0 {
                /* cleared, not what the pool held before */
                check(&what, || attach_rb(point, r), w, h, &vec![[0; 4]; (w * h) as usize]);
            }
            /* rendered into, so that the next definition, and the deletion,
             * find it in use */
            attached(
                || attach_rb(point, r),
                || {
                    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{what}");
                    if samples < 2 || cfg!(feature = "msaa-fbo") {
                        // SAFETY: a plain GL call.
                        unsafe { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT) };
                    }
                },
            );
            no_error(&what);
        }
        rig.work(rig.other);
        // SAFETY: one name.
        unsafe { glDeleteRenderbuffers(1, &r) };
        no_error("glDeleteRenderbuffers");
    }
}

#[test]
fn a_pbuffer() {
    sweep("an EGL pbuffer", |rig| {
        for &cfg in &rig.cfg {
            let s = rig.handle("eglCreatePbufferSurface", || pbuffer(rig.dpy, cfg, 32, 24), || ());
            use_and_destroy(rig, s, |_| ());
        }
    });
}

/// A window's rows are the caller's; its depth, its samples and, from the
/// first swap on, its other buffers are not. Without one of those the window
/// is rendered in place from then on, and no swap fails.
#[test]
fn a_window_surface() {
    sweep("a window surface", |rig| {
        for &cfg in &rig.cfg {
            let create = || {
                let mut win = GlesNativeWindow {
                    phys: 0x8000_0000,
                    width: 32,
                    height: 32,
                    stride_bytes: 32 * 4,
                    format: GLES_NATIVE_FORMAT_RGBA8888,
                };
                // SAFETY: a native window description, read during the call.
                unsafe { eglCreateWindowSurface(rig.dpy, cfg, &mut win, core::ptr::null()) }
            };
            let s = rig.handle("eglCreateWindowSurface", create, || ());
            use_and_destroy(rig, s, |s| {
                let refused = || with_platform(|p| p.refused.is_some());
                let (before, blocks) = (refused(), addresses());
                for n in 0..3 {
                    rig.work(rig.other);
                    let swap = || {
                        // SAFETY: the current surface.
                        let ok = unsafe { eglSwapBuffers(rig.dpy, s) };
                        assert_eq!((ok, egl_error()), (1, EGL_SUCCESS), "swap {n}");
                    };
                    assert!(!rig.refusable("eglSwapBuffers", swap), "swap {n}: a GL error");
                }
                let mut v = 0;
                // SAFETY: a live surface; room for one value.
                assert_eq!(unsafe { eglQuerySurface(rig.dpy, s, EGL_RENDER_BUFFER, &mut v) }, 1);
                let in_place = refused() && !before;
                assert_eq!(v, if in_place { EGL_SINGLE_BUFFER } else { EGL_BACK_BUFFER }, "the window's buffer");
                if in_place {
                    nothing_new("the buffers of a window rendered in place", &blocks);
                }
            });
        }
    });
}

/// Draw into `s`, run `f` on it, and destroy it after it was left.
fn use_and_destroy(rig: &Rig, s: EGLSurface, f: impl FnOnce(EGLSurface)) {
    rig.current(s);
    rig.work(rig.other);
    f(s);
    rig.current(rig.main);
    rig.work(rig.other);
    // SAFETY: a live surface.
    assert_eq!(unsafe { eglDestroySurface(rig.dpy, s) }, 1, "0x{:x}", egl_error());
}

/// An image of a texture and of a cube face, each with a sibling texture. The
/// source is then defined again, which takes it off the image, and everything
/// goes in an order of its own.
#[test]
fn an_image_with_a_sibling() {
    sweep("eglCreateImage with a sibling", |rig| {
        let none = core::ptr::null();
        let create = |target: EGLint, t: GLuint| {
            // SAFETY: a live texture; no attributes.
            unsafe { eglCreateImage(rig.dpy, rig.ctx, target as EGLenum, t as usize as EGLClientBuffer, none) }
        };
        let sibling = |img: EGLImage, what: &str, seed: u32, w, h| {
            let s = texture(GL_TEXTURE_2D);
            let attach = || {
                // SAFETY: a live image.
                unsafe { glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img) }
            };
            rig.step(what, attach, || ());
            check_2d(what, s, 0, w, h, seed);
            s
        };
        let destroy = |img: EGLImage| {
            // SAFETY: a live image.
            assert_eq!(unsafe { eglDestroyImage(rig.dpy, img) }, 1, "0x{:x}", egl_error());
        };
        for source_first in [false, true] {
            let t = texture(GL_TEXTURE_2D);
            image(GL_TEXTURE_2D, 0, GL_RGBA8, 20, 12, 1);
            no_error("the source");
            let source = || check_2d("the source", t, 0, 20, 12, 1);
            let img = rig.handle("eglCreateImage", || create(EGL_GL_TEXTURE_2D, t), source);
            let s = sibling(img, "a sibling", 1, 20, 12);
            // SAFETY: a live texture.
            unsafe { glBindTexture(GL_TEXTURE_2D, t) };
            rig.work(s);
            /* as any redefinition: refused, the source has no storage. The
             * sibling keeps the image's */
            rig.step_after(
                "the source defined again",
                || image(GL_TEXTURE_2D, 0, GL_RGBA8, 20, 12, 2),
                || {
                    no_storage("the source", || attach_2d(GL_TEXTURE_2D, t, 0));
                    check_2d("the sibling", s, 0, 20, 12, 1);
                },
            );
            check_2d("the source defined again", t, 0, 20, 12, 2);
            check_2d("the sibling", s, 0, 20, 12, 1);
            rig.work(s);
            if source_first {
                delete(t);
                destroy(img);
                check_2d("the sibling alone", s, 0, 20, 12, 1);
                delete(s);
            } else {
                delete(s);
                destroy(img);
                check_2d("the source alone", t, 0, 20, 12, 2);
                delete(t);
            }
        }

        let cube = texture(GL_TEXTURE_CUBE_MAP);
        faces().for_each(|(f, face)| image(face, 0, GL_RGBA8, 12, 12, f));
        no_error("the cube");
        let others = |but: u32| {
            for (f, face) in faces().filter(|&(f, _)| f != but) {
                check(&format!("face {f}"), || attach_2d(face, cube, 0), 12, 12, &rgba(f, 12, 12));
            }
        };
        let (f, face) = (2, GL_TEXTURE_CUBE_MAP_POSITIVE_X + 2);
        let img =
            rig.handle("an image of a face", || create(EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X + 2, cube), || others(6));
        let s = sibling(img, "a face's sibling", f, 12, 12);
        /* `cube_leaves_image`: refused, the cube still shares the image's */
        rig.step(
            "the face defined again",
            || image(face, 0, GL_RGBA8, 12, 12, 50),
            || {
                others(6);
                check_2d("the face's sibling", s, 0, 12, 12, f);
            },
        );
        others(f);
        check("the new face", || attach_2d(face, cube, 0), 12, 12, &rgba(50, 12, 12));
        check_2d("the face's sibling", s, 0, 12, 12, f);
        destroy(img);
        rig.work(s);
        delete(cube);
        check_2d("the face's sibling alone", s, 0, 12, 12, f);
        delete(s);
    });
}
