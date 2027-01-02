// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The release of a native pixmap's image storage waits for the GPU
//! (issue #24).
//!
//! The pixels behind an EGLImage of `EGL_NATIVE_PIXMAP_KHR` are the
//! application's memory, and the library knows them by a physical address
//! only: it can hold no reference, so the call that releases the last user
//! (the image handle, then no sibling, in either order) submits and waits for
//! the GPU work that names them before it returns
//! (`include/EGL/eglplatform.h`).
//!
//! The stand-in OSAL completes a kick only when it is waited for. Each kick
//! is marked at submit when its stream, or a block its stream points into,
//! holds an address inside the pixmap.
//!
//! - After the last release every kick that names the pixmap is submitted and
//!   complete, and glFinish submits no more: in both release orders, with the
//!   work flushed or only recorded, drawn into (with and without depth, as a
//!   texture or a renderbuffer sibling) or only sampled; also when the last
//!   sibling is respecified instead of deleted.
//! - A release that leaves the handle or a sibling alive does not wait, nor
//!   does the release of storage that came from a texture.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test egl_pixmap_release_waits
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The pixmap: a size the resolve engine copies as it is.
const W: u32 = 64;
const H: u32 = 32;
const BYTES: u64 = (W * H * 4) as u64;

/* ---- the stand-in OSAL --------------------------------------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The last fence handed out, and the last one a wait completed.
    fence: i64,
    completed: i64,
    waits: usize,
    /// Each kick's fence and the pixmaps (their GPU addresses) it names.
    kicks: Vec<(i64, Vec<u64>)>,
    /// The GPU addresses of the pixmaps mapped (`p_map_phys`).
    pixmaps: Vec<u64>,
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
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// A pixmap's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).gpu
        };
        with_platform(|p| p.pixmaps.push(gpu));
    }
    rc
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The pixmaps `words` name: an address inside one, in the stream or in the
/// first words of a block the stream points at (a texture's descriptor).
fn named(p: &Platform, words: &[u32]) -> Vec<u64> {
    let behind = |w: u64| -> Vec<u32> {
        let Some((base, m)) = p.allocs.range(..=w).next_back() else { return Vec::new() };
        let at = (w - base) as usize / 4;
        if p.pixmaps.contains(base) || at >= m.len() * 2 {
            return Vec::new();
        }
        // SAFETY: the allocation holds `m.len() * 2` words.
        let all = unsafe { core::slice::from_raw_parts(m.as_ptr() as *const u32, m.len() * 2) };
        all[at..].iter().take(64).copied().collect()
    };
    let all: Vec<u64> =
        words.iter().flat_map(|&w| core::iter::once(w).chain(behind(w.into()))).map(u64::from).collect();
    p.pixmaps.iter().copied().filter(|&base| all.iter().any(|&a| (base..base + BYTES).contains(&a))).collect()
}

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
        let names = named(p, words);
        p.fence += 1;
        p.kicks.push((p.fence, names));
        p.fence
    })
}

/// The GPU runs in order: waiting for a kick completes it and those before.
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

/* ---- GL ------------------------------------------------------------------ */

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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin highp vec4 p;\nout highp vec2 uv;\n\
                      void main() { gl_Position = p; uv = p.xy * 0.5 + 0.5; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

const FLAT: &str = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.5); }\n";
const SAMPLE: &str = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nin vec2 uv;\nout vec4 o;\n\
                      void main() { o = texture(s, uv); }\n";

struct Gl {
    dpy: EGLDisplay,
    flat: GLuint,
    sample: GLuint,
    /// The next pixmap's physical address.
    phys: u64,
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// An image of a new pixmap, and the GPU address of its rows.
fn pixmap(gl: &mut Gl) -> (EGLImage, u64) {
    gl.phys += 0x10_0000;
    let mut native = GlesNativeWindow {
        phys: gl.phys,
        width: W,
        height: H,
        stride_bytes: W * 4,
        format: GLES_NATIVE_FORMAT_RGBA8888,
    };
    // SAFETY: a live display; a native buffer's description, read during the call.
    let img = unsafe {
        eglCreateImageKHR(
            gl.dpy,
            core::ptr::null_mut(),
            EGL_NATIVE_PIXMAP_KHR as EGLenum,
            (&raw mut native).cast(),
            core::ptr::null(),
        )
    };
    assert!(!img.is_null(), "an image of a pixmap");
    (img, with_platform(|p| *p.pixmaps.last().unwrap()))
}

fn destroy(gl: &Gl, img: EGLImage) {
    // SAFETY: a live display and image.
    assert_eq!(unsafe { eglDestroyImageKHR(gl.dpy, img) }, 1, "eglDestroyImageKHR");
}

fn texture_of(img: EGLImage) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; a live image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
    }
    no_error("glEGLImageTargetTexture2DOES");
    t
}

/// What the recorded work does with the pixmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    DrawTexture,
    DrawRenderbuffer,
    DrawTextureDepth,
    DrawRenderbufferDepth,
    Sample,
}

const USES: [Use; 5] =
    [Use::DrawTexture, Use::DrawRenderbuffer, Use::DrawTextureDepth, Use::DrawRenderbufferDepth, Use::Sample];

/// A sibling of `img` that work has used, and what else was made for it.
struct Sibling {
    name: GLuint,
    renderbuffer: bool,
    framebuffer: GLuint,
    depth: GLuint,
}

impl Sibling {
    fn new(gl: &Gl, img: EGLImage, how: Use) -> Sibling {
        let renderbuffer = matches!(how, Use::DrawRenderbuffer | Use::DrawRenderbufferDepth);
        let depth_too = matches!(how, Use::DrawTextureDepth | Use::DrawRenderbufferDepth);
        let mut s = Sibling { name: 0, renderbuffer, framebuffer: 0, depth: 0 };
        // SAFETY: plain GL calls; a live image; QUAD is a static.
        unsafe {
            if renderbuffer {
                glGenRenderbuffers(1, &mut s.name);
                glBindRenderbuffer(GL_RENDERBUFFER, s.name);
                glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img as GLeglImageOES);
            } else {
                s.name = texture_of(img);
            }
            glViewport(0, 0, W as GLsizei, H as GLsizei);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDisable(GL_DEPTH_TEST);
            if how == Use::Sample {
                glUseProgram(gl.sample);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            } else {
                glBindTexture(GL_TEXTURE_2D, 0);
                glGenFramebuffers(1, &mut s.framebuffer);
                glBindFramebuffer(GL_FRAMEBUFFER, s.framebuffer);
                if renderbuffer {
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, s.name);
                } else {
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, s.name, 0);
                }
                if depth_too {
                    glGenRenderbuffers(1, &mut s.depth);
                    glBindRenderbuffer(GL_RENDERBUFFER, s.depth);
                    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W as GLsizei, H as GLsizei);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, s.depth);
                    glEnable(GL_DEPTH_TEST);
                }
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{how:?}");
                glUseProgram(gl.flat);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            }
        }
        no_error("use");
        s
    }

    fn delete(&self) {
        // SAFETY: plain GL calls; one name.
        unsafe {
            if self.renderbuffer {
                glDeleteRenderbuffers(1, &self.name);
            } else {
                glDeleteTextures(1, &self.name);
            }
        }
        no_error("delete of the sibling");
    }

    /// New storage for the sibling: it leaves the image's.
    fn respecify(&self) {
        // SAFETY: plain GL calls; no pixels.
        unsafe {
            if self.renderbuffer {
                glBindRenderbuffer(GL_RENDERBUFFER, self.name);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 16, 16);
            } else {
                glBindTexture(GL_TEXTURE_2D, self.name);
                glTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as GLint,
                    16,
                    16,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    core::ptr::null(),
                );
            }
        }
        no_error("respecification of the sibling");
    }

    /// What was made beside the sibling goes, and all work completes.
    fn clean(&self) {
        // SAFETY: plain GL calls; names made above or 0.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.framebuffer);
            glDeleteRenderbuffers(1, &self.depth);
            glFinish();
        }
        no_error("clean");
    }
}

/* ---- the checks ---------------------------------------------------------- */

fn waits() -> usize {
    with_platform(|p| p.waits)
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

/// `release` leaves a user of the storage: it waits for nothing.
fn no_wait(what: &str, release: impl FnOnce()) {
    let before = waits();
    release();
    assert_eq!(waits(), before, "{what} waited");
}

/// Nothing that names `rows` is left to the GPU: glFinish submits none, and
/// at least one kick did name it, all of them complete before that.
fn settled(what: &str, rows: u64) {
    let (submitted, completed) = with_platform(|p| (p.kicks.len(), p.completed));
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| {
        let naming = |k: &&(i64, Vec<u64>)| k.1.contains(&rows);
        assert!(!p.kicks[submitted..].iter().any(|k| naming(&k)), "{what}: work was still recorded");
        let of: Vec<i64> = p.kicks[..submitted].iter().filter(naming).map(|k| k.0).collect();
        assert!(!of.is_empty(), "{what}: no kick names the pixmap");
        assert!(of.iter().all(|&f| f <= completed), "{what}: kicks {of:?}, completed up to {completed}");
    });
}

fn last_release_waits(gl: &mut Gl) {
    for how in USES {
        for flushed in [false, true] {
            for image_first in [false, true] {
                let what = format!("{how:?}, flushed {flushed}, image first {image_first}");
                // SAFETY: a plain GL call.
                unsafe { glFinish() };
                let (img, rows) = pixmap(gl);
                let before = kicks();
                let s = Sibling::new(gl, img, how);
                if flushed {
                    // SAFETY: a plain GL call.
                    unsafe { glFlush() };
                    assert!(
                        with_platform(|p| p.kicks[before..].iter().any(|k| k.1.contains(&rows) && k.0 > p.completed)),
                        "{what}: the flushed kick is in flight"
                    );
                } else {
                    assert_eq!(kicks(), before, "{what}: the work is only recorded");
                }
                if image_first {
                    no_wait(&what, || destroy(gl, img));
                    s.delete();
                } else {
                    no_wait(&what, || s.delete());
                    destroy(gl, img);
                }
                settled(&what, rows);
                s.clean();
            }
        }
    }
}

/// Of two siblings only the last one's release waits, and a respecification
/// releases as a delete does.
fn the_last_sibling_waits(gl: &mut Gl) {
    for how in [Use::DrawTexture, Use::DrawRenderbuffer] {
        let what = format!("{how:?}, respecified");
        let (img, rows) = pixmap(gl);
        let other = texture_of(img);
        let s = Sibling::new(gl, img, how);
        no_wait(&what, || destroy(gl, img));
        // SAFETY: plain GL calls; one name.
        no_wait(&what, || unsafe { glDeleteTextures(1, &other) });
        s.respecify();
        settled(&what, rows);
        s.delete();
        s.clean();
    }
}

/// Storage that came from a texture is the library's: its release defers the
/// free and waits for nothing.
fn storage_of_a_texture_does_not_wait(gl: &mut Gl) {
    let mut source = 0;
    // SAFETY: plain GL and EGL calls; no pixels; the current context.
    let img = unsafe {
        glGenTextures(1, &mut source);
        glBindTexture(GL_TEXTURE_2D, source);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            W as GLint,
            H as GLint,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        let img = eglCreateImageKHR(
            gl.dpy,
            eglGetCurrentContext(),
            EGL_GL_TEXTURE_2D as EGLenum,
            source as usize as EGLClientBuffer,
            core::ptr::null(),
        );
        assert!(!img.is_null(), "an image of a texture: 0x{:x}", eglGetError());
        img
    };
    let s = Sibling::new(gl, img, Use::DrawTexture);
    no_wait("a texture's storage", || {
        destroy(gl, img);
        // SAFETY: plain GL calls; one name.
        unsafe { glDeleteTextures(1, &source) };
        s.delete();
    });
    s.clean();
}

#[test]
fn the_last_release_of_a_pixmaps_storage_waits_for_the_gpu() {
    // SAFETY: the one test of this binary; the tables are statics; plain EGL
    // calls with live handles and EGL_NONE-terminated lists.
    let (dpy, surface, ctx) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
        let size = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
        let surface = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surface, surface, ctx), 1, "eglMakeCurrent");
        (dpy, surface, ctx)
    };
    let mut gl = Gl { dpy, flat: program(FLAT), sample: program(SAMPLE), phys: 0x8000_0000 };

    storage_of_a_texture_does_not_wait(&mut gl);
    last_release_waits(&mut gl);
    the_last_sibling_waits(&mut gl);

    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, ctx);
        eglDestroySurface(dpy, surface);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
}
