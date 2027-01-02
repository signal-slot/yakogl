// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A transform-feedback capture whose vertex shader samples a texture reads
//! the texels on the CPU, so it first sees the GPU work they depend on (issue
//! #24, plan #583 item capture-sees-gpu-work):
//!
//! - a glClear of the texture still pending on a framebuffer that is no longer
//!   bound goes out, and is waited for;
//! - a render into an EGLImage's storage through one name is submitted and
//!   waited for when the capture samples another name of it.
//!
//! Runs on the Vivante back end over a stand-in OSAL that carries out the
//! resolve engine's fills on host memory when a kick is submitted: a render
//! recorded and not submitted leaves the old texels.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_capture_sees_gpu_work
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the resolve engine's fills ------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The destination of every resolve-engine fill carried out, in order.
    fills: Vec<u64>,
    faults: Vec<String>,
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
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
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

/// Carry out the resolve engine's fills of one stream on host memory. Every
/// fill here is of one colour or value over a whole image, so a tiled
/// destination's window is the same bytes as a linear one's: `w` x `h` pixels
/// of 32 bits from the destination on, under CLEAR_CONTROL's byte mask (four
/// bits a pixel, repeating every four pixels).
fn run_fills(p: &mut Platform, words: &[u32]) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    for (r, v) in writes(words) {
        regs.insert(r, v);
        if r != GC_RS_KICKER {
            continue;
        }
        let get = |r: u32| regs.get(&r).copied().unwrap_or(0);
        let clear = get(GC_RS_CLEAR_CONTROL);
        if clear & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
            p.faults.push(format!("a resolve-engine copy (config 0x{:x}), not a fill", get(GC_RS_CONFIG)));
            continue;
        }
        let window = get(GC_RS_WINDOW_SIZE);
        let (w, h) = ((window & 0xffff) as usize, (window >> 16) as usize);
        let dest = get(rs_pipe_dest_addr(0)) as u64;
        let value = get(rs_fill_value(0)).to_le_bytes();
        let Some((&base, a)) = p.allocs.range_mut(..=dest).next_back() else {
            p.faults.push(format!("a fill of 0x{dest:x}, which is no allocation"));
            continue;
        };
        let off = (dest - base) as usize;
        if off + w * h * 4 > a.size {
            p.faults.push(format!("a fill of {} bytes at 0x{dest:x}, past its allocation", w * h * 4));
            continue;
        }
        // SAFETY: the allocation holds `size` bytes, checked above.
        let mem = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for (k, px) in mem[off..off + w * h * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for (i, b) in px.iter_mut().enumerate() {
                if clear & (1 << ((k % 4) * 4 + i)) != 0 {
                    *b = value[i];
                }
            }
        }
        p.fills.push(dest);
    }
}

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
        run_fills(p, &words);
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

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

/// An application's native buffer: host memory of its own.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        unsafe { (*out).phys = phys };
    }
    rc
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// current EGL context (ES 3) on a pbuffer.
fn on_gc7000(case: impl FnOnce(EGLDisplay)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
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
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

/* ---- the textures ----------------------------------------------------------- */

/// A multiple of the resolve engine's window, and of a super-tile.
const SIZE: u32 = 64;

/// The upload and the clear colour, told apart in every channel but alpha.
const UPLOAD: [u8; 4] = [255, 0, 255, 255];
const CLEAR: [u8; 4] = [0, 255, 0, 255];

/// A new 2D texture name, bound, with nearest filtering.
fn new_texture() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// A texture of the library's own storage, every texel [`UPLOAD`].
fn uploaded_texture() -> GLuint {
    let name = new_texture();
    let data = UPLOAD.repeat((SIZE * SIZE) as usize);
    let n = SIZE as GLsizei;
    // SAFETY: plain GL calls; `data` holds SIZE x SIZE RGBA texels.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, data.as_ptr().cast())
    };
    no_error("glTexImage2D");
    name
}

/// A second texture name on the storage of texture `t`, through an EGLImage.
fn sibling(dpy: EGLDisplay, t: GLuint) -> GLuint {
    // SAFETY: plain EGL calls with the live current context.
    let img = unsafe {
        let c = eglGetCurrentContext();
        let buffer = t as usize as EGLClientBuffer;
        eglCreateImageKHR(dpy, c, EGL_GL_TEXTURE_2D as EGLenum, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an image of the texture");
    let name = new_texture();
    // SAFETY: a live image.
    unsafe { glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES) };
    no_error("glEGLImageTargetTexture2DOES");
    name
}

fn fills() -> usize {
    with_platform(|p| p.fills.len())
}

/// Record a whole clear to [`CLEAR`] of a framebuffer with texture `t` alone,
/// which stays bound: nothing is submitted.
fn pending_clear(t: GLuint) {
    let filled = fills();
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    no_error("glClear");
    assert_eq!(fills(), filled, "the clear waits for a draw or a flush");
}

fn unbind_framebuffer() {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
}

/// The pending clear goes into the open frame, as the render of a draw does:
/// recorded for the framebuffer bound, and not submitted.
fn record_unsubmitted() {
    let filled = fills();
    flush_pending_clear(context::current().expect("a context"));
    no_error("the clear is recorded");
    assert_eq!(fills(), filled, "the kick is not submitted");
}

/* ---- the capture ----------------------------------------------------------- */

/// The vec4 a vertex shader's look-up of texture `t` gives, captured by
/// transform feedback, as bytes.
fn capture(t: GLuint) -> [u8; 4] {
    let vs = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 v;\n\
              void main() { v = textureLod(s, vec2(0.5), 0.0); gl_Position = vec4(0.0); }\n";
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let mut out = [0u8; 4];
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, t);
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        let names = [c"v".as_ptr()];
        glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, core::ptr::null(), GL_DYNAMIC_READ);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glEnable(GL_RASTERIZER_DISCARD);
        glBeginTransformFeedback(GL_POINTS);
        glDrawArrays(GL_POINTS, 0, 1);
        no_error("the capture is not refused");
        glEndTransformFeedback();
        glDisable(GL_RASTERIZER_DISCARD);
        let m = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 16, GL_MAP_READ_BIT) as *const f32;
        assert!(!m.is_null(), "the buffer maps");
        for (i, v) in out.iter_mut().enumerate() {
            *v = (m.add(i).read_unaligned() * 255.0).round() as u8;
        }
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
        glUseProgram(0);
        glDeleteBuffers(1, &b);
    }
    out
}

/* ---- a clear left pending on a framebuffer that is not bound ---------------- */

#[test]
fn a_capture_sees_the_clear_of_an_unbound_framebuffer() {
    on_gc7000(|_| {
        let t = uploaded_texture();
        pending_clear(t);
        unbind_framebuffer();
        assert_eq!(capture(t), CLEAR);
    });
}

/// The control: glFlush sends the clear out.
#[test]
fn a_capture_sees_a_flushed_clear() {
    on_gc7000(|_| {
        let t = uploaded_texture();
        pending_clear(t);
        unbind_framebuffer();
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        assert_eq!(capture(t), CLEAR);
    });
}

/* ---- a render through another name of an EGLImage's storage ------------------ */

#[test]
fn a_capture_through_a_sibling_sees_the_recorded_render() {
    on_gc7000(|dpy| {
        let a = uploaded_texture();
        let b = sibling(dpy, a);
        pending_clear(a);
        record_unsubmitted();
        unbind_framebuffer();
        assert_eq!(capture(b), CLEAR);
    });
}

#[test]
fn a_capture_through_a_sibling_sees_the_pending_clear() {
    on_gc7000(|dpy| {
        let a = uploaded_texture();
        let b = sibling(dpy, a);
        pending_clear(a);
        unbind_framebuffer();
        assert_eq!(capture(b), CLEAR);
    });
}

/// The control: the name rendered through records the kick.
#[test]
fn a_capture_through_the_rendered_name_sees_the_recorded_render() {
    on_gc7000(|dpy| {
        let a = uploaded_texture();
        let _b = sibling(dpy, a);
        pending_clear(a);
        record_unsubmitted();
        unbind_framebuffer();
        assert_eq!(capture(a), CLEAR);
    });
}
