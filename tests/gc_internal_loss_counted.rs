// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (Vivante), issue #24: a submit or a wait that the back end makes
//! for a reason of its own, and that fails, is counted as lost GPU work
//! (`backend::gpu_work_lost`), so the next glReadPixels withholds its pixels.
//!
//! The GL core's wrappers count what flush, finish and the kick wait return.
//! The back end also ends a frame by itself, where no wrapper sees the
//! result: before a draw the arena or the stream has no room for, before a
//! draw that leaves a 4x target, before the samples of a destroyed surface are
//! freed, before a mipmap chain; and it waits by itself for a stream slot, for
//! a padded 4x resolve and before the CPU reads tiled storage. Each test makes
//! one of those fail once and checks
//!
//! - the count: one more, no matter which entry point met the failure;
//! - glReadPixels: the caller's buffer is as it was, and the read after that
//!   one, with nothing lost since, fills it (the control: the buffer was left
//!   alone because of the loss).
//!
//! The GL core and the back end are the real ones. The stand-in OSAL runs no
//! stream: a kick completes when it is waited for, `submit` and `wait` fail
//! when the test says so.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_internal_loss_counted
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{gpu_work_lost, owned_layout, read_texels, GlesTextureBind, TexelRect};
use yakogl::backend::{GLES_TEXBIND_OWNED_MS, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_MS, GLES_TEXTYPE_CUBE};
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
use yakogl::vivante::backend::{gc_init, gc_kick_id, gc_shutdown, yakogl_backend_vivante};

/* ---- the stand-in OSAL --------------------------------------------------- */

#[derive(Default)]
struct Platform {
    bump: u64,
    fence: i64,
    /// The newest fence waited for with success: what has completed.
    done: i64,
    /// Kicks handed to `submit`, refused ones too.
    submits: usize,
    /// The next this many submits are refused.
    refuse: usize,
    /// The next this many waits fail; their kicks stay unfinished.
    bad_waits: usize,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL, the back end and the count are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// Memory is never given back: a static of the library that still names a
/// block must find memory.
unsafe extern "C" fn p_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 28 {
        return -12;
    }
    let cpu = Vec::leak(vec![0u64; size.div_ceil(8)]).as_mut_ptr() as *mut c_void;
    let gpu = with_platform(|p| {
        /* one bump over every heap: no two blocks share an address */
        p.bump += (size as u64).next_multiple_of(4096);
        heap + 0x1000 + p.bump - (size as u64).next_multiple_of(4096)
    });
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.submits += 1;
        if p.refuse > 0 {
            p.refuse -= 1;
            return -5;
        }
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        if p.bad_waits > 0 {
            p.bad_waits -= 1;
            return -110;
        }
        p.done = p.done.max(fence);
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The back end up on a fresh platform, `case`, and the back end down.
fn on_back_end(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, ..Platform::default() });
    // SAFETY: SERIAL is held; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    with_platform(|p| (p.refuse, p.bad_waits) = (0, 0));
    gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// [`on_back_end`] with a 64x64 context that has drawn and read once.
fn on_gc7000(case: impl FnOnce()) {
    on_back_end(|| {
        // SAFETY: the back end is up.
        let ctx = unsafe { yakogl::gl::context::gl_context_create(64, 64) };
        assert!(!ctx.is_null(), "a context");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            draw_state();
            quad();
            assert!(read_fills(), "nothing is lost yet");
            case()
        }));
        with_platform(|p| (p.refuse, p.bad_waits) = (0, 0));
        // SAFETY: the context made above.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    });
}

/* ---- GL helpers ---------------------------------------------------------- */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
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

/// Vertices a large draw reads: with [`LARGE`] of them one draw's copy takes
/// most of half the back end's 1 MiB arena.
const LARGE: GLsizei = 30_000;
static VERTICES: [[f32; 4]; LARGE as usize] = [[0.0, 0.0, 0.0, 1.0]; LARGE as usize];

/// A white program and [`VERTICES`] as a client array.
fn draw_state() {
    const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    // SAFETY: plain GL calls; the vertices are a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, VERTICES.as_ptr().cast());
    }
    assert_eq!(err(), GL_NO_ERROR);
}

fn draw(vertices: GLsizei) {
    // SAFETY: a plain GL call; `draw_state` set the array.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, vertices) };
}

fn quad() {
    draw(6);
    assert_eq!(err(), GL_NO_ERROR);
}

/// Did glReadPixels write the caller's buffer? It writes all of it or none.
fn read_fills() -> bool {
    const KEPT: u8 = 0xa5;
    let mut px = [KEPT; 4 * 4 * 4];
    // SAFETY: room for 4x4 RGBA8 pixels.
    unsafe { glReadPixels(0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    assert_eq!(err(), GL_NO_ERROR, "a lost picture has no GL error");
    let kept = px.iter().filter(|&&b| b == KEPT).count();
    assert!(kept == 0 || kept == px.len(), "half a picture: {px:x?}");
    kept == 0
}

/// `lose` loses work once: one more in the count, the next read leaves its
/// buffer alone and counts nothing, and the one after that fills it.
fn lost_once(what: &str, lose: impl FnOnce()) {
    let before = gpu_work_lost();
    lose();
    with_platform(|p| assert_eq!((p.refuse, p.bad_waits), (0, 0), "{what}: the failure was met"));
    assert_eq!(gpu_work_lost().wrapping_sub(before), 1, "{what}: counted once");
    assert!(!read_fills(), "{what}: the picture was never drawn, and glReadPixels hands it out");
    assert_eq!(gpu_work_lost().wrapping_sub(before), 1, "{what}: the read loses nothing more");
    quad();
    assert!(read_fills(), "{what}: nothing was lost since");
}

fn refuse_next_submit() {
    with_platform(|p| (p.refuse, p.submits) = (1, 0));
}

fn submits() -> usize {
    with_platform(|p| p.submits)
}

/// A complete 4x RGBA8 framebuffer of `side` x `side`, bound.
#[cfg(feature = "msaa-fbo")]
fn framebuffer_4x(side: GLsizei) -> GLuint {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, side, side);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR);
    fb
}

fn bind(fb: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/* ---- the frames the back end ends by itself ------------------------------ */

/// Two draws' vertex copies fit the arena, the third's does not: the frame
/// with the first two is submitted, and refused.
#[test]
fn a_refused_submit_of_a_full_arena_is_counted() {
    on_gc7000(|| {
        lost_once("a full arena", || {
            refuse_next_submit();
            for n in 1..=3 {
                draw(LARGE);
                assert_eq!(err(), GL_NO_ERROR, "draw {n} is recorded");
            }
            assert_eq!(submits(), 1, "the third draw ended the frame");
        });
    });
}

/// Small draws until the command stream is full: the draw that does not fit
/// is taken back, the stream before it submitted, and refused.
#[test]
fn a_refused_submit_of_a_full_stream_is_counted() {
    on_gc7000(|| {
        lost_once("a full stream", || {
            refuse_next_submit();
            for n in 0..20_000 {
                /* another scissor each time: state to write again */
                // SAFETY: a plain GL call.
                unsafe { glScissor(0, 0, 1 + n % 60, 1 + n % 50) };
                // SAFETY: a plain GL call.
                unsafe { glEnable(GL_SCISSOR_TEST) };
                draw(3);
                assert_eq!(err(), GL_NO_ERROR, "draw {n} is recorded");
                if submits() != 0 {
                    break;
                }
            }
            // SAFETY: a plain GL call.
            unsafe { glDisable(GL_SCISSOR_TEST) };
            assert_eq!(submits(), 1, "the stream filled up");
        });
    });
}

/// A level-0 render is still in the open frame when glGenerateMipmap ends
/// it, and that kick is refused; the chain itself is drawn from what level 0
/// held before.
#[test]
fn a_refused_kick_of_level_0_inside_generate_mipmap_is_counted() {
    on_gc7000(|| {
        let (mut fb, mut tex) = (0, 0);
        // SAFETY: plain GL calls; no texels are passed.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            let rgba = GL_RGBA as GLint;
            glTexImage2D(GL_TEXTURE_2D, 0, rgba, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glGenFramebuffers(1, &mut fb);
            bind(fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            /* the chain's storage exists before the render that counts */
            glGenerateMipmap(GL_TEXTURE_2D);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        quad();
        assert!(read_fills());
        lost_once("level 0's render", || {
            quad();
            refuse_next_submit();
            // SAFETY: a plain GL call.
            unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
            assert_eq!(err(), GL_NO_ERROR);
            assert_eq!(submits(), 2, "level 0's render, then the chain");
        });
    });
}

/* ---- the waits the back end makes by itself ------------------------------ */

/// Every stream slot holds a kick still running: the next draw waits for the
/// oldest, the wait fails and the draw is dropped with GL_OUT_OF_MEMORY. The
/// kick it waited for is lost as well, which that error does not say.
#[test]
fn a_failed_wait_for_a_stream_slot_is_counted() {
    on_gc7000(|| {
        lost_once("a stream slot", || {
            with_platform(|p| p.bad_waits = 1);
            for _ in 0..16 {
                draw(6);
                match err() {
                    GL_NO_ERROR => {}
                    e => {
                        assert_eq!(e, GL_OUT_OF_MEMORY);
                        return;
                    }
                }
                // SAFETY: a plain GL call.
                unsafe { glFlush() };
            }
            panic!("no draw waited for a slot");
        });
    });
}

/// The CPU read of tiled storage waits for the kick that renders it: the
/// failure is counted, and the hook writes nothing.
#[test]
fn a_failed_finish_before_a_read_of_tiled_storage_is_counted() {
    on_gc7000(|| {
        let mut mem = OsalGpuMem::ZERO;
        const BYTES: u32 = 64 * 1024;
        // SAFETY: a writable descriptor.
        assert_eq!(unsafe { p_gpu_alloc(0x1000_0000, BYTES as usize, 0, &mut mem) }, 0);
        lost_once("a tiled texture's render", || {
            quad();
            let b = GlesTextureBind {
                format: GLES_TEXFMT_RGBA8,
                type_: GLES_TEXTYPE_CUBE,
                layers: 6,
                base_gpu: mem.gpu,
                cpu: mem.cpu,
                width: 16,
                height: 16,
                bytes: BYTES,
                mip_levels: 1,
                owned: 1,
                target_kick: gc_kick_id(),
                ..GlesTextureBind::ZERO
            };
            let r = TexelRect { w: 4, h: 4, ..Default::default() };
            let mut out = [0xa5u8; 64];
            with_platform(|p| p.bad_waits = 1);
            // SAFETY: `out` holds 4 rows of 4 texels; `b` names a live block.
            assert!(!unsafe { read_texels(&b, &r, out.as_mut_ptr(), 16) });
            assert_eq!(out, [0xa5; 64]);
        });
    });
}

/// The CPU read of a 4x image that holds its samples runs a resolve kick of
/// its own: the submit of the open frame before it, that kick's submit and
/// the wait for it are each counted when they fail.
#[test]
fn a_failed_resolve_copy_is_counted() {
    on_gc7000(|| {
        let l = owned_layout(GLES_TEXTYPE_2D_MS, GLES_TEXFMT_RGBA8, 64, 64, 1, 1).expect("a 4x layout");
        let mut mem = OsalGpuMem::ZERO;
        // SAFETY: a writable descriptor.
        assert_eq!(unsafe { p_gpu_alloc(0x1000_0000, l.bytes as usize, 0, &mut mem) }, 0);
        let b = GlesTextureBind {
            format: GLES_TEXFMT_RGBA8,
            type_: GLES_TEXTYPE_2D_MS,
            layers: 1,
            mip_levels: 1,
            base_gpu: mem.gpu,
            width: 64,
            height: 64,
            bytes: l.bytes,
            owned: GLES_TEXBIND_OWNED_MS,
            ..GlesTextureBind::ZERO
        };
        for (what, open, refuse) in
            [("the frame before the resolve", true, 1), ("the resolve's submit", false, 1), ("its wait", false, 0)]
        {
            lost_once(what, || {
                if open {
                    quad();
                }
                with_platform(|p| (p.refuse, p.bad_waits) = (refuse, 1 - refuse));
                let mut out = [0xa5u8; 64];
                let r = TexelRect { w: 4, h: 4, ..Default::default() };
                // SAFETY: `out` holds 4 rows of 4 texels; `b` names a live block.
                assert!(!unsafe { read_texels(&b, &r, out.as_mut_ptr(), 16) });
                assert_eq!(out, [0xa5; 64]);
            });
        }
    });
}

/* ---- what the GL core counts already ------------------------------------- */

/// A refused glFlush or glFinish and a failed wait in glFinish are counted by
/// the GL core's wrappers, and by nobody else.
#[test]
fn a_loss_the_gl_core_counts_is_counted_once() {
    on_gc7000(|| {
        for (what, refuse, finish) in
            [("glFlush refused", true, false), ("glFinish refused", true, true), ("glFinish's wait", false, true)]
        {
            lost_once(what, || {
                quad();
                with_platform(|p| (p.refuse, p.bad_waits) = (usize::from(refuse), usize::from(!refuse)));
                // SAFETY: plain GL calls.
                unsafe {
                    if finish {
                        glFinish()
                    } else {
                        glFlush()
                    }
                };
            });
        }
    });
}

/* ---- 4x targets: the builds that keep their samples ---------------------- */

#[cfg(feature = "msaa-fbo")]
mod msaa {
    use super::*;

    /// A draw to another target ends the stream of a 4x target (its samples
    /// are in the renderbuffer's own storage; nothing is resolved there).
    #[test]
    fn a_refused_submit_on_leaving_a_4x_target_is_counted() {
        on_gc7000(|| {
            framebuffer_4x(32);
            lost_once("leaving a 4x target", || {
                quad();
                bind(0);
                refuse_next_submit();
                quad();
                assert_eq!(submits(), 1, "the draw ended the 4x frame");
            });
        });
    }

    /// A 4x surface in linear rows (a pbuffer) whose size the resolve engine
    /// does not take is resolved into a temporary and copied out of it after
    /// a wait for its kick. That wait fails in the submit that leaves the
    /// surface, in glFlush and in glFinish. (A 4x renderbuffer has no such
    /// copy: its samples stay in its own storage, whatever its size.)
    #[cfg(feature = "test-knobs")]
    #[test]
    fn a_failed_wait_for_a_padded_resolve_is_counted_once() {
        use yakogl::gl::egl::*;
        use yakogl::gl::egl_consts::*;
        use yakogl::vivante::backend::gc_debug_set_msaa;
        on_back_end(|| {
            gc_debug_set_msaa(1); /* the 4x config is offered only then */
            // SAFETY: the back end is up; each list ends with EGL_NONE.
            unsafe {
                let dpy = eglGetDisplay(core::ptr::null_mut());
                assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
                let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
                let want = [EGL_SAMPLES, 4, EGL_RED_SIZE, 8, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_NONE];
                assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
                assert_eq!(n, 1, "a 4x config");
                let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
                let size = [EGL_WIDTH, 17, EGL_HEIGHT, 17, EGL_NONE];
                let pb = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
                assert_eq!(eglMakeCurrent(dpy, pb, pb, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
                draw_state();
                quad();
                assert!(read_fills());
                /* another target to leave the surface for */
                let (mut other, mut rb) = (0, 0);
                glGenFramebuffers(1, &mut other);
                glBindFramebuffer(GL_FRAMEBUFFER, other);
                glGenRenderbuffers(1, &mut rb);
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 17, 17);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                assert_eq!(err(), GL_NO_ERROR);
                for (what, end) in [
                    ("leaving", (|| quad()) as fn()),
                    // SAFETY: plain GL calls.
                    ("glFlush", || glFlush()),
                    ("glFinish", || glFinish()),
                ] {
                    lost_once(what, || {
                        bind(0);
                        quad();
                        bind(other);
                        with_platform(|p| p.bad_waits = 1);
                        end();
                    });
                }
                eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
                eglTerminate(dpy);
            }
            gc_debug_set_msaa(0);
        });
    }

    /// Destroying a 4x surface ends the open frame before the samples kept
    /// under its page are freed: here the frame drew into that surface's page
    /// neighbour or, as the back end cannot tell, into the surface itself.
    #[cfg(feature = "test-knobs")]
    #[test]
    fn a_refused_submit_before_a_surface_s_samples_go_is_counted() {
        use yakogl::gl::egl::*;
        use yakogl::gl::egl_consts::*;
        use yakogl::vivante::backend::{gc_attachment_gone, gc_debug_set_msaa};
        on_back_end(|| {
            gc_debug_set_msaa(1); /* the 4x config is offered only then */
            // SAFETY: the back end is up; each list ends with EGL_NONE.
            unsafe {
                let dpy = eglGetDisplay(core::ptr::null_mut());
                assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
                let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
                let want = [EGL_SAMPLES, 4, EGL_RED_SIZE, 8, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_NONE];
                assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
                assert_eq!(n, 1, "a 4x config");
                let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
                let size = [EGL_WIDTH, 32, EGL_HEIGHT, 32, EGL_NONE];
                let pb = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
                assert_eq!(eglMakeCurrent(dpy, pb, pb, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
                draw_state();
                quad();
                assert!(read_fills());
                let id = (0..=u32::MAX >> 12)
                    .map(|page| 0x8000_0000 | page)
                    .find(|&id| yakogl::vivante::msaa_fbo::kept_id(id).is_some())
                    .expect("the surface's samples are kept");
                lost_once("the open frame", || {
                    quad();
                    refuse_next_submit();
                    gc_attachment_gone(id);
                    assert_eq!(submits(), 1, "the frame ended first");
                });
                eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
                eglTerminate(dpy);
            }
            gc_debug_set_msaa(0);
        });
    }
}
