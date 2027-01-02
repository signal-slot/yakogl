// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: image storage that only fits once freed memory is returned is
//! allocated, not refused (issue #24). A GPU block freed while a kick may
//! still use it is held until that kick completes, and comes back to the
//! pool at a later gpu_alloc or gpu_free (src/osal/gc_frees.h). So deleting
//! an image and creating another one in the same unsubmitted frame must
//! submit and wait once before GL_OUT_OF_MEMORY.
//!
//! The stand-in OSAL has a pool of a settable size and holds freed blocks as
//! the Zephyr GC OSAL does: for the frame being recorded, else for the last
//! kick submitted. A kick completes only when it is waited for.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_alloc_after_held_free
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::GcKick;

/* ---- the stand-in OSAL ------------------------------------------------ */

#[derive(Default)]
struct Platform {
    /// Live blocks (held ones too) by GPU address.
    allocs: BTreeMap<u64, (Box<[u64]>, usize)>,
    next: u64,
    /// Bytes the pool gives out at once.
    limit: u64,
    live: u64,
    /// Freed blocks and the fence each waits for.
    held: Vec<(u64, i64)>,
    frame_open: bool,
    submitted: i64,
    completed: i64,
    waits: u64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

impl Platform {
    fn release(&mut self, gpu: u64) {
        if let Some((mem, size)) = self.allocs.remove(&gpu) {
            self.live -= size as u64;
            /* leaked: addresses are not reused, so a stale one is seen */
            core::mem::forget(mem);
        }
    }

    fn drain(&mut self) {
        let completed = self.completed;
        let (done, held) = std::mem::take(&mut self.held).into_iter().partition(|&(_, f)| f <= completed);
        self.held = held;
        for (gpu, _) in Vec::<(u64, i64)>::into_iter(done) {
            self.release(gpu);
        }
    }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.drain();
        if size == 0 || p.live + size as u64 > p.limit {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        p.next += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.next;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, (mem, size));
        p.live += size as u64;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() {
            let fence = if p.frame_open { p.submitted + 1 } else { p.submitted };
            p.held.push((m.gpu, fence));
            p.drain();
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
        0
    })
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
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

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// Bring the back end up on the stand-in OSAL and run `case` on a context,
/// after one frame that has made what a program and a frame keep for good.
fn on_gc7000(case: impl FnOnce(GLuint)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, (mem, _)) in core::mem::take(&mut p.allocs) {
            core::mem::forget(mem);
        }
        let next = p.next;
        *p = Platform { next, limit: 1 << 30, ..Platform::default() };
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null());
    let prog = link(
        "#version 300 es\nin highp vec4 a_position;\nvoid main() {\n  gl_Position = a_position;\n}\n",
        "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\n\
         void main() {\n  o = texture(s, vec2(0.5));\n}\n",
    );
    let t = texture(64);
    draw(prog);
    // SAFETY: one name.
    unsafe {
        glDeleteTextures(1, &t);
        glFinish();
    }
    no_error("warm-up");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(prog)));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    yakogl::vivante::backend::gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// One quad with `prog`, left in the open frame.
fn draw(prog: GLuint) {
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    assert!(with_platform(|p| p.frame_open), "the draw is not submitted yet");
}

/// A `size` square RGBA8 texture on unit 0, and glGetError left to the caller.
fn texture_unchecked(size: GLsizei) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; no data.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let f = GL_RGBA8 as GLint;
        glTexImage2D(GL_TEXTURE_2D, 0, f, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    t
}

fn texture(size: GLsizei) -> GLuint {
    let t = texture_unchecked(size);
    no_error("glTexImage2D");
    t
}

/// A `size` square compressed ETC2 texture.
fn compressed(size: GLsizei) -> GLuint {
    let mut t: GLuint = 0;
    let data = vec![0u8; (size * size / 2) as usize];
    // SAFETY: plain GL calls; `data` holds the whole image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let n = data.len() as GLsizei;
        glCompressedTexImage2D(GL_TEXTURE_2D, 0, GL_COMPRESSED_RGB8_ETC2, size, size, 0, n, data.as_ptr().cast());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    t
}

/// A renderbuffer of `format`, `size` square, bound.
fn renderbuffer(format: GLenum, size: GLsizei) -> GLuint {
    let mut r: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut r);
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, format, size, size);
    }
    r
}

/// Leave the pool room for what is live now and one and a half times `one`.
fn limit_to_one_and_a_half(before: u64) {
    with_platform(|p| p.limit = p.live + (p.live - before) / 2);
}

fn live() -> u64 {
    with_platform(|p| p.live)
}

fn waits() -> u64 {
    with_platform(|p| p.waits)
}

#[test]
fn a_texture_deleted_and_created_in_one_unsubmitted_frame_is_allocated() {
    on_gc7000(|prog| {
        let before = live();
        let a = texture(512);
        limit_to_one_and_a_half(before);
        draw(prog);
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &a) };
        assert!(live() > with_platform(|p| p.limit) - (1 << 20), "the freed block is held");
        let w = waits();
        let _b = texture(512);
        assert_eq!(waits(), w + 1, "one wait gave the held block back");
    });
}

#[test]
fn a_compressed_texture_deleted_and_created_in_one_unsubmitted_frame_is_allocated() {
    on_gc7000(|prog| {
        let before = live();
        let a = compressed(1024);
        no_error("glCompressedTexImage2D");
        limit_to_one_and_a_half(before);
        draw(prog);
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &a) };
        let _b = compressed(1024);
        no_error("glCompressedTexImage2D after the delete");
    });
}

#[test]
fn a_renderbuffer_deleted_and_created_in_one_unsubmitted_frame_is_allocated() {
    for format in [GL_RGBA8, GL_DEPTH24_STENCIL8] {
        on_gc7000(|prog| {
            let mut fb: GLuint = 0;
            // SAFETY: one name.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
            }
            let before = live();
            let a = renderbuffer(format, 512);
            no_error("glRenderbufferStorage");
            limit_to_one_and_a_half(before);
            let point = if format == GL_RGBA8 { GL_COLOR_ATTACHMENT0 } else { GL_DEPTH_STENCIL_ATTACHMENT };
            // SAFETY: plain GL calls.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, a) };
            let t = texture(16);
            draw(prog);
            // SAFETY: one name each.
            unsafe {
                glDeleteRenderbuffers(1, &a);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteTextures(1, &t);
            }
            let _b = renderbuffer(format, 512);
            no_error("glRenderbufferStorage after the delete");
        });
    }
}

#[test]
fn a_request_that_never_fits_is_out_of_memory_after_one_wait_at_most() {
    on_gc7000(|prog| {
        let a = texture(512);
        with_platform(|p| p.limit = p.live + (256 << 10));
        draw(prog);
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &a) };
        let w = waits();
        let _b = texture_unchecked(2048);
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_OUT_OF_MEMORY);
        assert!(waits() <= w + 1, "{} waits", waits() - w);
        /* everything submitted has completed: nothing is held to wait for */
        let (w, kicks) = (waits(), with_platform(|p| p.submitted));
        let _c = texture_unchecked(2048);
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_OUT_OF_MEMORY);
        let _r = renderbuffer(GL_RGBA8, 2048);
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_OUT_OF_MEMORY);
        assert_eq!((waits(), with_platform(|p| p.submitted)), (w, kicks));
    });
}

#[test]
fn an_allocation_that_fits_makes_no_wait() {
    on_gc7000(|prog| {
        let a = texture(512);
        draw(prog);
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &a) };
        let (w, kicks) = (waits(), with_platform(|p| p.submitted));
        let _b = texture(512);
        let _r = renderbuffer(GL_RGBA8, 512);
        let _c = compressed(256);
        no_error("allocations that fit");
        assert_eq!((waits(), with_platform(|p| p.submitted)), (w, kicks));
    });
}
