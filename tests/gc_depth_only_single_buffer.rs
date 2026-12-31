// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: a draw with no colour surface into a super-tiled depth surface
//! has PE_LOGIC_OP SINGLE_BUFFER 2 (issues #7, #24, #1281).
//!
//! The field is the pixel engine's one layout switch for the colour and the
//! depth surface of a draw. Under 1, a linear colour's value, the engine
//! writes the depth row-linear whether or not PE_DEPTH_CONFIG says
//! SUPER_TILED (measured on the Armadillo-X2, `owned::window_depth_offset`).
//! Mesa's etnaviv uses 2 for a framebuffer without a colour buffer
//! (etnaviv_state.c, "Single buffer setup"). A shadow map drawn under 1 into
//! an owned depth texture is written row-linear and sampled super-tiled.
//!
//! From the streams submitted, for each draw the state in force at it:
//!
//! - a depth-only draw into an owned depth texture: SUPER_TILED and 2;
//! - a single-sampled window drawn with draw buffer GL_NONE: its depth is
//!   row-linear, no SUPER_TILED and 1;
//! - in one stream, a window's draw after a depth-only one and a depth-only
//!   one after a window's: the word is written again for each.
//!
//! What the engine does with the words is a board's to show (glmark2's
//! `[shadow]` scene).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_depth_only_single_buffer
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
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
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// The window's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).gpu
        };
        with_platform(|p| p.allocs.remove(&gpu).map(core::mem::forget));
    }
    rc
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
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
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// What a draw command of a stream runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Drawn {
    /// PE_LOGIC_OP's SINGLE_BUFFER field.
    single_buffer: u32,
    /// PE_DEPTH_CONFIG has SUPER_TILED.
    super_tiled: bool,
    /// PE_LOGIC_OP was written since the draw command before.
    written: bool,
}

/// The draw commands of the streams submitted since `kicks0`, in order.
fn drawn_since(kicks0: usize) -> Vec<Drawn> {
    let (mut logic, mut depth, mut written) = (None, None, false);
    let mut out = Vec::new();
    with_platform(|p| {
        for words in &p.kicks[kicks0..] {
            let mut i = 0usize;
            while i < words.len() {
                let w = words[i];
                i += match w & 0xf800_0000 {
                    GC_OP_LOAD_STATE => {
                        let count = ((w >> 16) & 0x3ff) as usize;
                        for (k, v) in words[i + 1..].iter().take(count).enumerate() {
                            match (w & 0xffff) * 4 + 4 * k as u32 {
                                GC_PE_LOGIC_OP => (logic, written) = (Some(*v), true),
                                GC_PE_DEPTH_CONFIG => depth = Some(*v),
                                _ => {}
                            }
                        }
                        1 + count
                    }
                    GC_OP_DRAW_INSTANCED => {
                        out.push(Drawn {
                            single_buffer: (logic.expect("PE_LOGIC_OP before a draw") >> 8) & 3,
                            super_tiled: depth.expect("PE_DEPTH_CONFIG before a draw") & GC_PE_DEPTH_SUPER_TILED != 0,
                            written,
                        });
                        written = false;
                        4
                    }
                    GC_OP_STALL => 2,
                    _ => 1,
                };
                /* commands start on a 64-bit boundary */
                i = i.next_multiple_of(2);
            }
        }
    });
    out
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

const SIDE: u32 = 128;

/// Run `case` with the Vivante back end up on the stand-in OSAL, an ES 3
/// context and a linear RGBA8888 window current in it, and the program and
/// the depth test of every draw set.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let dpy = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        dpy
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window(dpy);
        let prog = program(FS);
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
            glEnable(GL_DEPTH_TEST);
            glUseProgram(prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        }
        case();
    }));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// A single-sampled window with a depth buffer, current in a new context.
fn window(dpy: EGLDisplay) {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value; EGL_NONE-terminated
    // lists; a native window description, read during the call.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        let get = |c, a| {
            let mut v = 0;
            assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
            v
        };
        let cfg = all[..n as usize]
            .iter()
            .copied()
            .find(|&c| get(c, EGL_SAMPLES) <= 1 && get(c, EGL_RED_SIZE) == 8 && get(c, EGL_DEPTH_SIZE) == 24)
            .expect("a config");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let mut win = GlesNativeWindow {
            phys: 0x8000_0000,
            width: SIDE,
            height: SIDE,
            stride_bytes: SIDE * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        let s = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!s.is_null(), "a window: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1, "0x{:x}", eglGetError());
    }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

/// A framebuffer of one depth texture and no colour attachment (a shadow
/// map's). The window stays bound.
fn shadow_map() -> GLuint {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, SIDE as GLsizei, SIDE as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    fb
}

/// Draw the quad into framebuffer `fb`.
fn draw(fb: GLuint) {
    // SAFETY: plain GL calls; the array set in `on_gc7000`.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// The draw commands `f` records, submitted together.
fn recorded(f: impl FnOnce()) -> Vec<Drawn> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        let refused = gc_refused_draws();
        let kicks0 = kicks();
        f();
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(gc_refused_draws(), refused, "refused");
        assert_eq!(kicks(), kicks0 + 1, "one stream");
        drawn_since(kicks0)
    }
}

const SHADOW: Drawn = Drawn { single_buffer: 2, super_tiled: true, written: true };
const WINDOW: Drawn = Drawn { single_buffer: 1, super_tiled: false, written: true };

#[test]
fn a_depth_only_draw_into_an_owned_depth_texture_is_single_buffer_2() {
    on_gc7000(|| {
        let fb = shadow_map();
        assert_eq!(recorded(|| draw(fb)), [SHADOW]);
    });
}

#[test]
fn a_window_drawn_with_no_draw_buffer_keeps_single_buffer_1() {
    on_gc7000(|| {
        // SAFETY: one draw buffer of the default framebuffer.
        unsafe { glDrawBuffers(1, [GL_NONE].as_ptr()) };
        assert_eq!(recorded(|| draw(0)), [WINDOW]);
    });
}

#[test]
fn the_word_is_written_again_between_depth_only_and_colour_draws() {
    on_gc7000(|| {
        let fb = shadow_map();
        let d = recorded(|| {
            for fb in [fb, 0, fb, 0] {
                draw(fb);
            }
        });
        assert_eq!(d, [SHADOW, WINDOW, SHADOW, WINDOW]);
    });
}
