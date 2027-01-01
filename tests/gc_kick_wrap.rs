// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Vivante back end across the wrap of its 32-bit kick counter (issue
//! #29208; the rule is src/core/kick_order.rs): a finished job reads
//! finished, a running one pending, and a wait takes the job it is for.
//!
//! GL and EGL calls run through the GL core against the back end's real
//! table (src/vivante/backend.rs), with the counter set a few kicks before
//! `u32::MAX` (`set_last_kick`). The OSAL is a stand-in whose jobs finish
//! only when the test says so ([`complete`]) or the library waits; each wait
//! is kept with its fence, which says which job an id meant. With
//! `test-knobs` the mipmap chain also stays in the open kick and is waited
//! for by its id (`gc_chain_open_kick`).
//!
//! The fences wrap too: the GC7000 driver (driver/src/vivante/gc_render.c)
//! numbers them in 32 bits, 0 left out, and the OSAL hands them on in an
//! `int64_t`, so after `u32::MAX` comes 1. The `..._fence_wrap` cases set
//! the stand-in's counter a few jobs before that.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-vivante", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use yakogl::backend::{kick_id, kick_pending, wait_kick};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
#[cfg(feature = "test-knobs")]
use yakogl::vivante::backend::gc_debug_set_chain_open_kick;
use yakogl::vivante::backend::{set_last_kick, yakogl_backend_vivante};

/* ---- the mock OSAL ----------------------------------------------------------- */

#[derive(Default)]
struct Jobs {
    /// The fence of the last job submitted, and how many were.
    last: i64,
    submits: usize,
    /// Every fence waited for, in order.
    waits: Vec<i64>,
    /// The jobs finished: those up to this fence.
    done: i64,
    /// Bytes of GPU addresses handed out in each heap.
    bump: [u64; 2],
    log: Vec<String>,
}

static JOBS: Mutex<Jobs> =
    Mutex::new(Jobs { last: 0, submits: 0, waits: Vec::new(), done: 0, bump: [0; 2], log: Vec::new() });

fn watched() -> MutexGuard<'static, Jobs> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

fn log_lines() -> Vec<String> {
    watched().log.clone()
}

/// Host memory at `gpu`, kept for the life of the process.
unsafe fn give(gpu: u64, size: usize, out: *mut OsalGpuMem) {
    let cpu = Box::leak(vec![0u64; size.div_ceil(8).max(1)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
}

/// Memory at a 32-bit GPU address above the heap's base, handed out once.
unsafe extern "C" fn m_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 64 << 20 {
        return -12;
    }
    let gpu = {
        let mut j = watched();
        let at = &mut j.bump[usize::from(heap >= 0x8000_0000)];
        let gpu = heap + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        gpu
    };
    // SAFETY: the caller's descriptor.
    unsafe { give(gpu, size, out) };
    0
}

/// The window's pages, at a GPU address `m_alloc` does not hand out.
unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    unsafe { give(phys, size, out) };
    0
}

unsafe extern "C" fn m_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    let mut j = watched();
    j.submits += 1;
    j.last = if j.last == i64::from(u32::MAX) { 1 } else { j.last + 1 };
    j.last
}

/// Is fence `a` after fence `b` on the driver's 32-bit counter?
fn later(a: i64, b: i64) -> bool {
    b == 0 || (a as u32).wrapping_sub(b as u32) as i32 > 0
}

unsafe extern "C" fn m_wait(fence: i64, _timeout_us: i64) -> i32 {
    let mut j = watched();
    j.waits.push(fence);
    if later(fence, j.done) {
        j.done = fence;
    }
    0
}

unsafe extern "C" fn m_completed() -> i64 {
    watched().done
}

unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -95
}

/// The library only calls the log hook as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: a NUL-terminated line.
    let s = unsafe { core::ffi::CStr::from_ptr(line) }.to_string_lossy().into_owned();
    watched().log.push(s);
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: Some(m_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: a two-pointer function has the variadic one's calling
    // convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The installed mock; the back end is shut down when it is dropped.
struct Base(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Base {
    fn drop(&mut self) {
        yakogl::backend::shutdown();
    }
}

fn install(fences: u32) -> Base {
    static LOCK: Mutex<()> = Mutex::new(());
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    /* the addresses go on: each is handed out once */
    let mut j = watched();
    *j = Jobs { bump: j.bump, last: i64::from(fences), done: i64::from(fences), ..Jobs::default() };
    drop(j);
    // SAFETY: statics; the lock serialises the tests.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
    }
    Base(g)
}

/// The fence of the last job submitted.
fn last_fence() -> i64 {
    watched().last
}

/// The GPU finishes the job of `fence` and those before it.
fn complete(fence: i64) {
    let mut j = watched();
    if later(fence, j.done) {
        j.done = fence;
    }
}

/// The fences waited for inside `f`, and its answer.
fn waits<R>(f: impl FnOnce() -> R) -> (Vec<i64>, R) {
    let n = watched().waits.len();
    let r = f();
    (watched().waits[n..].to_vec(), r)
}

/* ---- the scene --------------------------------------------------------------- */

const SIZE: i32 = 64;
const WINDOW_PHYS: u64 = 0x3000_0000;
/// The last kick submitted when a scene starts, and the kicks it takes at
/// least to be well past the wrap.
const START: u32 = u32::MAX - 4;
const STEPS: usize = 10;
/// The last job's fence when a fence-wrap scene starts.
const FENCE_START: u32 = u32::MAX - 4;
/// A last kick far from the ids' wrap, for the fence-wrap cases.
const PLAIN_KICKS: u32 = 7;

const PLAIN_VS: &str = "attribute vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const PLAIN_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }\n";
const SAMPLE_VS: &str = "attribute vec4 a_position;\nvarying vec2 v_coord;\n\
    void main() { v_coord = a_position.xy * 0.5 + 0.5; gl_Position = a_position; }\n";
const SAMPLE_FS: &str = "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_coord;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_coord); }\n";

static TRIANGLE: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];

/// A window the application pipelines (its swap waits for the frame before
/// by that frame's kick id) with a current ES 3 context, and two programs.
struct Scene {
    dpy: EGLDisplay,
    surface: EGLSurface,
    ctx: EGLContext,
    plain: GLuint,
    sample: GLuint,
    /* dropped last: the back end goes after the context */
    _base: Base,
}

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls; the strings live for the calls.
    unsafe {
        let p = glCreateProgram();
        for (type_, src) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
            let c = CString::new(src).unwrap();
            let s = glCreateShader(type_);
            glShaderSource(s, 1, [c.as_ptr()].as_ptr(), core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {:?}", log_lines());
        p
    }
}

/// The scene with every job done and `last` as the last kick submitted.
fn scene(last: u32) -> Scene {
    scene_with_fences(last, 0)
}

/// [`scene`] with the fence of the last job, done, at `fences` before the
/// library starts.
fn scene_with_fences(last: u32, fences: u32) -> Scene {
    let base = install(fences);
    // SAFETY: EGL calls with live handles and EGL_NONE-terminated lists.
    let (dpy, surface, ctx) = unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "{:?}", log_lines());
        let list =
            [EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_RED_SIZE, 8, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, _) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a window config");
        let mut win = GlesNativeWindow {
            phys: WINDOW_PHYS,
            width: SIZE as u32,
            height: SIZE as u32,
            stride_bytes: SIZE as u32 * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888 | GLES_NATIVE_WINDOW_PIPELINED,
        };
        let surface = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!surface.is_null(), "a window: 0x{:x} {:?}", eglGetError(), log_lines());
        let version = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surface, surface, ctx), 1, "{:?}", log_lines());
        glDisable(GL_DEPTH_TEST);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, TRIANGLE.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        (dpy, surface, ctx)
    };
    let (plain, sample) = (program(PLAIN_VS, PLAIN_FS), program(SAMPLE_VS, SAMPLE_FS));
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    set_last_kick(last);
    Scene { dpy, surface, ctx, plain, sample, _base: base }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let none = core::ptr::null_mut();
        // SAFETY: the handles `scene` made, under the mock's lock.
        unsafe {
            eglMakeCurrent(self.dpy, none, none, none);
            eglDestroyContext(self.dpy, self.ctx);
            eglDestroySurface(self.dpy, self.surface);
            eglTerminate(self.dpy);
        }
    }
}

impl Scene {
    /// A clear and a draw into framebuffer `fbo`, of `texture` or plain: the
    /// id of the kick it is in.
    fn draw(&self, fbo: GLuint, texture: Option<GLuint>) -> u32 {
        // SAFETY: plain GL calls on live names.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glViewport(0, 0, SIZE, SIZE);
            glClear(GL_COLOR_BUFFER_BIT);
            glUseProgram(if texture.is_some() { self.sample } else { self.plain });
            glBindTexture(GL_TEXTURE_2D, texture.unwrap_or(0));
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        }
        let id = kick_id();
        assert_ne!(id, 0, "0 is no kick");
        assert!(kick_pending(id), "kick {id} is being recorded");
        id
    }

    fn swap(&self) {
        // SAFETY: the live surface, current.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, self.surface) }, 1, "{:?}", log_lines());
    }

    /// A GL and an EGL fence sync behind what was recorded so far.
    fn syncs(&self) -> (GLsync, EGLSync) {
        // SAFETY: a current context; no attributes.
        unsafe {
            let gl = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            let egl = eglCreateSync(self.dpy, EGL_SYNC_FENCE as EGLenum, core::ptr::null());
            assert!(!gl.is_null() && !egl.is_null());
            (gl, egl)
        }
    }

    /// Whether the two syncs are signaled: both or neither.
    fn signaled(&self, s: (GLsync, EGLSync)) -> bool {
        let (mut gl, mut egl): (GLint, EGLAttrib) = (0, 0);
        // SAFETY: live syncs and out pointers.
        unsafe {
            glGetSynciv(s.0, GL_SYNC_STATUS, 1, core::ptr::null_mut(), &mut gl);
            assert_eq!(eglGetSyncAttrib(self.dpy, s.1, EGL_SYNC_STATUS, &mut egl), 1);
        }
        let (gl, egl) = (gl as GLenum == GL_SIGNALED, egl == EGL_SIGNALED as EGLAttrib);
        assert_eq!(gl, egl, "the GL and the EGL sync agree");
        gl
    }

    fn delete(&self, s: (GLsync, EGLSync)) {
        // SAFETY: live syncs.
        unsafe {
            glDeleteSync(s.0);
            eglDestroySync(self.dpy, s.1);
        }
    }
}

/// A texture of `SIZE` x `SIZE` texels.
fn texture() -> GLuint {
    let mut tex = 0;
    let texels = vec![0x40u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: plain GL calls with a live out pointer and texels of the size named.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        let p = texels.as_ptr() as *const c_void;
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, SIZE, SIZE, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    tex
}

/* ---- the cases --------------------------------------------------------------- */

/// A pipelined window's swap leaves its own frame running and waits for the
/// frame before, that one alone, at every frame across the wrap.
#[test]
fn a_swap_waits_for_the_frame_before_and_no_other() {
    let frames = swaps(&scene(START));
    assert!(frames[0].0 > frames[STEPS - 1].0, "the ids wrapped: {frames:?}");
}

/// The same while the fences wrap.
#[test]
fn a_swap_waits_for_the_frame_before_across_the_fence_wrap() {
    let frames = swaps(&scene_with_fences(PLAIN_KICKS, FENCE_START));
    assert!(frames[0].1 > frames[STEPS - 1].1, "the fences wrapped: {frames:?}");
}

/// [`STEPS`] frames, each swapped: every frame's kick id and fence.
fn swaps(s: &Scene) -> Vec<(u32, i64)> {
    let mut frames: Vec<(u32, i64)> = Vec::new();
    for i in 0..STEPS {
        let (waited, id) = waits(|| {
            let id = s.draw(0, None);
            s.swap();
            id
        });
        assert!(!frames.iter().any(|f| f.0 == id), "frame {i}: id {id} is a kick's already");
        assert!(kick_pending(id), "frame {i}: kick {id} runs");
        for f in &frames {
            assert!(!kick_pending(f.0), "frame {i}: kick {} has finished", f.0);
        }
        /* the first swap has no frame before it */
        assert_eq!(waited, frames.last().map(|f| f.1).into_iter().collect::<Vec<_>>(), "frame {i}, kick {id}");
        frames.push((id, last_fence()));
    }
    frames
}

/// A sync is unsignaled while its job runs and signaled once it finished,
/// with no wait; a client wait takes the sync's own job and submits nothing.
#[test]
fn a_sync_follows_its_own_job() {
    let s = scene(START);
    let mut old = None;
    for i in 0..STEPS {
        let id = s.draw(0, None);
        let sync = s.syncs();
        let fence = last_fence();
        assert!(kick_pending(id), "step {i}: kick {id} runs");
        assert!(!s.signaled(sync), "step {i}: the sync of kick {id}, which runs");
        if let Some(o) = old.take() {
            assert!(s.signaled(o), "step {i}: the sync of the job before, which finished");
            s.delete(o);
        }
        let submits = watched().submits;
        if i % 2 == 0 {
            complete(fence);
            let (waited, signaled) = waits(|| s.signaled(sync));
            assert!(signaled && waited.is_empty(), "step {i}: kick {id} finished");
        } else {
            // SAFETY: live syncs.
            let (waited, rc) = waits(|| unsafe {
                if i % 4 == 1 {
                    eglClientWaitSync(s.dpy, sync.1, 0, EGL_FOREVER) as GLenum == EGL_CONDITION_SATISFIED as GLenum
                } else {
                    glClientWaitSync(sync.0, 0, u64::MAX) == GL_CONDITION_SATISFIED
                }
            });
            assert!(rc, "step {i}");
            /* the job before may be taken back too, finished above */
            assert_eq!(waited.last(), Some(&fence), "step {i}: the wait for kick {id}");
            assert!(waited.iter().all(|&f| f <= fence), "step {i}: no later job: {waited:?}");
            assert!(s.signaled(sync), "step {i}");
        }
        assert!(!kick_pending(id), "step {i}: kick {id} finished");
        assert_eq!(watched().submits, submits, "step {i}: nothing submitted");
        old = Some(sync);
    }
}

/// A sync made with nothing recorded since the last submit stands for the
/// last job submitted, whatever its id: `kick_id() - 1` is not "no kick"
/// when that job is the last before the wrap.
#[test]
fn a_sync_with_nothing_recorded_is_the_last_jobs() {
    let s = scene(START);
    for i in 0..STEPS {
        let id = s.draw(0, None);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let sync = s.syncs();
        assert!(!s.signaled(sync), "step {i}: kick {id} runs");
        complete(last_fence());
        assert!(s.signaled(sync), "step {i}: kick {id} finished");
        s.delete(sync);
    }
}

/// An id any number of kicks old is a finished one: nothing to wait for and
/// nothing submitted.
#[test]
fn an_old_id_is_not_pending() {
    let s = scene(7);
    let open = s.draw(0, None);
    let submits = watched().submits;
    for old in [7, 1, u32::MAX, u32::MAX - 1, 0x8000_0008, 0x8000_0007, 0x7fff_ffff, 100] {
        assert!(!kick_pending(old), "{old}, the last kick submitted being 7");
        assert_eq!(waits(|| wait_kick(old)), (vec![], Some(0)), "{old}");
    }
    assert!(kick_pending(open));
    assert_eq!(watched().submits, submits, "the open job is still open");
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
    for old in [7, 1, u32::MAX, 0x8000_0009] {
        assert!(!kick_pending(old), "{old}, with kick {open} running");
        assert_eq!(waits(|| wait_kick(old)), (vec![], Some(0)), "{old}");
    }
    assert!(kick_pending(open));
}

/// Two jobs outstanding: a wait for the older leaves the newer running.
#[test]
fn a_wait_for_the_older_of_two_jobs_leaves_the_newer() {
    for last in [u32::MAX - 3, u32::MAX - 2, u32::MAX - 1, u32::MAX, 5] {
        let s = scene(last);
        let a = s.draw(0, None);
        let (sync_a, fence_a) = (s.syncs(), last_fence());
        let b = s.draw(0, None);
        let (sync_b, fence_b) = (s.syncs(), last_fence());
        assert!(fence_a < fence_b && kick_pending(a) && kick_pending(b), "kicks {a} and {b} run");
        // SAFETY: a live sync.
        let (waited, rc) = waits(|| unsafe { glClientWaitSync(sync_a.0, 0, u64::MAX) });
        assert_eq!((waited, rc), (vec![fence_a], GL_CONDITION_SATISFIED), "the wait for kick {a}");
        assert!(s.signaled(sync_a) && !s.signaled(sync_b), "kick {a} finished, {b} runs");
        assert!(!kick_pending(a) && kick_pending(b));
        let c = s.draw(0, None);
        assert!(!kick_pending(a) && kick_pending(b), "kick {c} is open, {b} runs");
        complete(fence_b);
        assert!(s.signaled(sync_b) && !kick_pending(b) && kick_pending(c), "{b} finished, {c} is open");
        s.delete(sync_a);
        s.delete(sync_b);
    }
}

/// Jobs in every stream slot across the wrap: a wait for one takes that job
/// alone, `glFinish` leaves none running, and an id whose slot was reused is
/// finished.
#[test]
fn a_wait_takes_the_job_of_its_id_in_any_slot() {
    for last in [u32::MAX - 4, u32::MAX - 3, u32::MAX - 2, u32::MAX - 1, u32::MAX, 5] {
        let s = scene(last);
        let jobs: Vec<(u32, i64)> = (0..4)
            .map(|_| {
                let id = s.draw(0, None);
                // SAFETY: a plain GL call.
                unsafe { glFlush() };
                (id, last_fence())
            })
            .collect();
        for (i, &(id, fence)) in jobs.iter().enumerate() {
            assert!(jobs[i..].iter().all(|j| kick_pending(j.0)), "from kick {id} on they run: {jobs:?}");
            assert_eq!(waits(|| wait_kick(id)), (vec![fence], Some(0)), "the wait for kick {id}: {jobs:?}");
            assert!(jobs[..=i].iter().all(|j| !kick_pending(j.0)), "up to kick {id} they finished: {jobs:?}");
        }
        let more: Vec<u32> = (0..6).map(|_| s.draw(0, None)).collect();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert!(jobs.iter().map(|j| j.0).chain(more).all(|id| !kick_pending(id)), "all finished, from {last}");
    }
}

/// Jobs outstanding while the fences wrap: a job with a small new fence runs
/// although the last one done has a large old one. It reads pending, a wait
/// takes it, and `glFinish` takes what still runs.
#[test]
fn a_job_past_the_fence_wrap_is_pending_until_it_is_done() {
    for fences in u32::MAX - 6..=u32::MAX {
        let s = scene_with_fences(PLAIN_KICKS, fences);
        for step in 0..STEPS {
            let id = s.draw(0, None);
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
            let fence = last_fence();
            assert!(kick_pending(id), "step {step}: kick {id} of fence {fence} runs");
            if step % 2 == 0 {
                assert_eq!(waits(|| wait_kick(id)), (vec![fence], Some(0)), "step {step}: kick {id}");
            } else {
                // SAFETY: a plain GL call.
                let (waited, ()) = waits(|| unsafe { glFinish() });
                assert!(waited.contains(&fence), "step {step}: glFinish waits for fence {fence}: {waited:?}");
            }
            assert!(!kick_pending(id), "step {step}: kick {id} finished");
        }
        assert!(last_fence() < i64::from(fences), "the fences wrapped: {}", last_fence());
    }
}

/// A stream slot is recorded again only after its job is done, also when the
/// job that still runs in it has a fence from past the wrap.
#[test]
fn a_slot_waits_for_its_job_across_the_fence_wrap() {
    /* the setup submits a job: the first one recorded is still before it */
    for fences in u32::MAX - 6..=u32::MAX - 2 {
        let s = scene_with_fences(PLAIN_KICKS, fences);
        let mut jobs = Vec::new();
        for step in 0..STEPS {
            let (waited, _) = waits(|| s.draw(0, None));
            /* four stream slots (GC_FRAMES): the job four back holds this one */
            let holder: Vec<i64> = jobs.len().checked_sub(4).map(|i| jobs[i]).into_iter().collect();
            assert_eq!(waited, holder, "step {step}: {jobs:?}");
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
            jobs.push(last_fence());
        }
        assert!(jobs[STEPS - 1] < jobs[0], "the fences wrapped: {jobs:?}");
    }
}

/// `kick_id() - 1` names the last job submitted, also while that is the job
/// of `u32::MAX` and the id is 1, which no job has then.
#[test]
fn the_id_before_the_open_kick_is_the_last_jobs() {
    let s = scene(u32::MAX - 1);
    let open = s.draw(0, None);
    assert_eq!(open, u32::MAX);
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
    let fence = last_fence();
    let named = kick_id().wrapping_sub(1);
    assert_eq!((kick_id(), named), (2, 1));
    assert!(kick_pending(named), "the job of u32::MAX runs");
    assert_eq!(waits(|| wait_kick(named)), (vec![fence], Some(0)));
    assert!(!kick_pending(named) && !kick_pending(u32::MAX));
}

/// The CPU's write of a texture whose mipmap chain the GPU draws waits for
/// the chain's jobs, also when they are the first after the wrap.
#[test]
fn a_write_waits_for_the_mipmap_chains_job() {
    chains(false, START, 0);
}

/// The same while the fences wrap: the chain is waited for by its fence.
#[test]
fn a_write_waits_for_the_mipmap_chains_job_across_the_fence_wrap() {
    chains(false, PLAIN_KICKS, FENCE_START);
}

/// The same with the chain left in the open kick and waited for by its id.
#[cfg(feature = "test-knobs")]
#[test]
fn a_write_waits_for_the_mipmap_chains_kick_by_its_id() {
    chains(true, START, 0);
}

/// The same while the fences wrap.
#[cfg(feature = "test-knobs")]
#[test]
fn a_write_waits_for_the_mipmap_chains_kick_across_the_fence_wrap() {
    chains(true, PLAIN_KICKS, FENCE_START);
}

/// `open_kick`: `gc_chain_open_kick`, which only a `test-knobs` build has.
fn chains(open_kick: bool, last: u32, fences: u32) {
    /// The knob back off, however the case ends.
    struct Knob;
    impl Drop for Knob {
        fn drop(&mut self) {
            #[cfg(feature = "test-knobs")]
            gc_debug_set_chain_open_kick(0);
        }
    }
    let _s = scene_with_fences(last, fences);
    let _knob = Knob;
    #[cfg(feature = "test-knobs")]
    gc_debug_set_chain_open_kick(i32::from(open_kick));
    let texels = [0x80u8; 8 * 8 * 4];
    let mut ids = Vec::new();
    let mut chain_fences = Vec::new();
    for i in 0..STEPS {
        let tex = texture();
        let (id, submits) = (kick_id(), watched().submits);
        // SAFETY: a plain GL call on the bound texture.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        let made = watched().submits - submits;
        assert_eq!(made, usize::from(!open_kick), "step {i}: the GPU draws the chain: {:?}", log_lines());
        assert!(kick_pending(id), "step {i}: the chain's kick {id} runs");
        // SAFETY: plain GL calls; the box's texels.
        let (waited, ()) = waits(|| unsafe {
            let p = texels.as_ptr() as *const c_void;
            glTexSubImage2D(GL_TEXTURE_2D, 0, 8, 8, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, p);
            assert_eq!(glGetError(), GL_NO_ERROR);
        });
        /* with the knob the wait submitted the chain's kick itself */
        assert_eq!(watched().submits, submits + 1, "step {i}: kick {id}");
        assert!(waited.contains(&last_fence()), "step {i}: the write waits for kick {id}: {waited:?}");
        assert!(!kick_pending(id), "step {i}: kick {id} finished");
        ids.push(id);
        chain_fences.push(last_fence());
        // SAFETY: plain GL calls on a live name.
        unsafe {
            glFinish();
            glDeleteTextures(1, &tex);
        }
    }
    if fences == 0 {
        assert!(ids[0] > ids[STEPS - 1], "the ids wrapped: {ids:?}");
    } else {
        assert!(chain_fences[0] > chain_fences[STEPS - 1], "the fences wrapped: {chain_fences:?}");
    }
}
