// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back-end steps of a V3D 7.1 draw (src/core/draw_steps.rs), as
//! src/v3d/table71.rs laps them: draws through the GL core's entry points
//! with `yakogl_backend_v3d71` as `g_backend`, and the one report each makes
//! to the OSAL.
//!
//! The OSAL is tests/v3d71_table_rig/mod.rs's with a clock that moves
//! [`TICK`] a read, so a step's time is its laps. A submit, a wait and, where
//! a test says so, an allocation move the clock by [`SLOW`] more: the step
//! that holds that time is the step the call landed in. A submit and a wait
//! inside a draw are `BackFrame`'s, as in the other back ends.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use v3d71_table_rig::{log_lines, logs_with, osal_counts, rig, Rig};
use yakogl::backend;
use yakogl::draw_steps::{OsalDrawStats, Step, DRAW_STEPS};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_CLOCK_NS, OSAL_QUERY_DRAW_STATS};
use yakogl::v3d::table71::REFUSAL_PREFIX;

const W: GLsizei = 64;
const TICK: u64 = 1000;
const SLOW: u64 = 1_000_000_000;

/* ---- the OSAL ------------------------------------------------------------------------- */

static CLOCK: AtomicU64 = AtomicU64::new(0);
static SLOW_ALLOC: AtomicBool = AtomicBool::new(false);
static REPORTS: Mutex<Vec<OsalDrawStats>> = Mutex::new(Vec::new());
/// The rig's table, which the calls below forward to.
static RIG_OPS: OnceLock<&'static OsalOps> = OnceLock::new();

fn under() -> &'static OsalOps {
    RIG_OPS.get().expect("installed by Gl::new")
}

unsafe extern "C" fn q(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    if what == OSAL_QUERY_CLOCK_NS && out_sz == 8 {
        // SAFETY: a u64 out-parameter of the size given.
        unsafe { *(out as *mut u64) = CLOCK.fetch_add(TICK, Ordering::Relaxed) };
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS && out_sz == core::mem::size_of::<OsalDrawStats>() {
        // SAFETY: the library's report of the size checked above.
        let d = unsafe { *(out as *const OsalDrawStats) };
        REPORTS.lock().unwrap_or_else(|e| e.into_inner()).push(d);
        return 0;
    }
    // SAFETY: forwarded as given.
    unsafe { (under().query.unwrap())(what, out, out_sz) }
}

unsafe extern "C" fn submit(desc: *const c_void, len: usize) -> i64 {
    CLOCK.fetch_add(SLOW, Ordering::Relaxed);
    // SAFETY: forwarded as given.
    unsafe { (under().submit.unwrap())(desc, len) }
}

unsafe extern "C" fn wait(fence: i64, timeout_us: i64) -> i32 {
    CLOCK.fetch_add(SLOW, Ordering::Relaxed);
    // SAFETY: forwarded as given.
    unsafe { (under().wait.unwrap())(fence, timeout_us) }
}

unsafe extern "C" fn gpu_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if SLOW_ALLOC.load(Ordering::Relaxed) {
        CLOCK.fetch_add(SLOW, Ordering::Relaxed);
    }
    // SAFETY: forwarded as given.
    unsafe { (under().gpu_alloc.unwrap())(heap, size, flags, out) }
}

fn timed_ops() -> &'static OsalOps {
    static OPS: OnceLock<OsalOps> = OnceLock::new();
    OPS.get_or_init(|| {
        let u = under();
        OsalOps {
            init: u.init,
            shutdown: u.shutdown,
            gpu_alloc: Some(gpu_alloc),
            gpu_free: u.gpu_free,
            mmu_map: u.mmu_map,
            map_phys: u.map_phys,
            gpu_write: u.gpu_write,
            gpu_read: u.gpu_read,
            cache_flush: u.cache_flush,
            cache_invd: u.cache_invd,
            submit: Some(submit),
            wait: Some(wait),
            completed: u.completed,
            reg_read: u.reg_read,
            reg_write: u.reg_write,
            query: Some(q),
            log: u.log,
            wait_vblank: u.wait_vblank,
            present: u.present,
            lock: u.lock,
            unlock: u.unlock,
            thread_id: u.thread_id,
            display_busy: u.display_busy,
        }
    })
}

/* ---- the GL side ---------------------------------------------------------------------- */

const VS: &str = "attribute vec4 a_pos;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_pos.xy; }\n\0";
const FS: &str = "precision mediump float;\nuniform vec4 u_c;\nvarying vec2 v_uv;\n\
                  void main() { gl_FragColor = u_c + vec4(v_uv, 0.0, 1.0); }\n\0";
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                      void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";

struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

impl Gl {
    /// The table initialised, a context current, the program of `fs` and a
    /// triangle in a buffer object bound; then the timed OSAL installed.
    fn new(fs: &str) -> Gl {
        let rig = rig();
        let _ = RIG_OPS.set(yakogl::osal::ops().expect("the rig's OSAL"));
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        // SAFETY: the context is current.
        unsafe {
            program(fs);
            let v: [f32; 6] = [-1.0, -1.0, 1.0, -1.0, 0.0, 1.0];
            let mut vbo: GLuint = 0;
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(
                GL_ARRAY_BUFFER,
                core::mem::size_of_val(&v) as GLsizeiptr,
                v.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, core::ptr::null());
            glEnableVertexAttribArray(0);
        }
        // SAFETY: the table forwards to the rig's, which stays.
        unsafe { osal_set_ops(timed_ops()) };
        REPORTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        Gl { ctx, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        SLOW_ALLOC.store(false, Ordering::Relaxed);
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn program(fs: &str) {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
}

/// An empty 2D texture, or one holding `texels`.
unsafe fn texture(internal: GLenum, format: GLenum, type_: GLenum, texels: *const c_void) -> GLuint {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, W, W, 0, format, type_, texels);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

/// One `glDrawArrays`, and the back end's report of it. A draw makes two:
/// the GL core's timer ends before the back end's starts.
fn draw(what: &str) -> OsalDrawStats {
    REPORTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // SAFETY: a current context, a linked program and three vertices bound.
    let e = unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
    let got = std::mem::take(&mut *REPORTS.lock().unwrap_or_else(|e| e.into_inner()));
    assert_eq!(got.len(), 2, "{what}: the GL core's report and the back end's: {got:?}");
    assert!(got.iter().all(|r| (r.untimed, r.upload) == (0, 0)), "{what}: {got:?}");
    assert!(got[0].ns[Step::BackRest as usize..].iter().all(|&t| t == 0), "{what}: {got:?}");
    assert!(got[1].ns[..Step::BackRest as usize].iter().all(|&t| t == 0), "{what}: {got:?}");
    got[1]
}

fn ns(r: &OsalDrawStats, s: Step) -> u64 {
    r.ns[s as usize]
}

/// The back-end steps that hold a [`SLOW`] call.
fn slow_steps(r: &OsalDrawStats) -> Vec<usize> {
    (Step::BackRest as usize..DRAW_STEPS).filter(|&s| r.ns[s] >= SLOW).collect()
}

/* ---- the tests ------------------------------------------------------------------------ */

/// The laps of a draw that submits and waits for nothing: draw_call laps
/// BackRest (the checks), BackDs, BackFrame and BackEmit (the dry run);
/// stage_entry BackRest (the program), BackUniforms (its lists, then the
/// words), BackTextures and BackVertex; the draw's end BackRest.
#[test]
fn a_draw_reports_each_back_end_step_it_passes_through() {
    use Step::*;
    let _g = Gl::new(FS);
    for what in ["the first draw of a frame", "a draw behind it"] {
        let r = draw(what);
        for (s, laps) in [
            (BackRest, 3),
            (BackDs, 1),
            (BackTextures, 1),
            (BackFrame, 1),
            (BackUniforms, 2),
            (BackVertex, 1),
            (BackEmit, 1),
        ] {
            assert_eq!(ns(&r, s), laps * TICK, "{what}: {s:?}: {r:?}");
        }
    }
    assert_eq!(osal_counts(), (0, 0), "nothing was submitted or waited for");
}

/// A queue's first draw waits for the job in flight: BackFrame.
#[test]
fn the_wait_for_the_job_in_flight_is_back_frames() {
    let _g = Gl::new(FS);
    draw("the first draw");
    // SAFETY: a current context.
    unsafe { glFlush() };
    let before = osal_counts().1;
    let r = draw("the draw behind a submitted job");
    assert_eq!(osal_counts().1, before + 1, "the draw waited");
    assert_eq!(slow_steps(&r), [Step::BackFrame as usize], "{r:?}");
}

/// A draw on another framebuffer submits the frame before and waits for it:
/// both BackFrame.
#[test]
fn a_frame_submitted_by_a_draw_is_back_frames() {
    let _g = Gl::new(FS);
    draw("the first draw");
    // SAFETY: a current context.
    unsafe {
        let colour = texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
    }
    let (kicks, waits) = osal_counts();
    let r = draw("the draw on the framebuffer object");
    assert_eq!(osal_counts(), (kicks + 1, waits + 1), "a submit and a wait");
    assert_eq!(slow_steps(&r), [Step::BackFrame as usize], "{r:?}");
    assert!(ns(&r, Step::BackFrame) >= 2 * SLOW, "{r:?}");
}

/// Depth texels the CPU wrote are seeded into the kept buffer once the job
/// in flight completed: that wait is met inside the depth/stencil step and is
/// BackFrame's all the same, and the seeding stays BackDs's.
#[test]
fn a_wait_inside_the_depth_step_is_back_frames() {
    let _g = Gl::new(FS);
    draw("the first draw");
    // SAFETY: a current context; the depth texels live through the upload.
    unsafe {
        glFlush();
        let colour = texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        let texels = vec![1.0f32; (W * W) as usize];
        let depth = texture(GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, texels.as_ptr() as *const c_void);
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        glEnable(GL_DEPTH_TEST);
    }
    let waits = osal_counts().1;
    let r = draw("the draw that seeds the depth");
    assert_eq!(osal_counts().1, waits + 1, "the seeding waited");
    assert_eq!(slow_steps(&r), [Step::BackFrame as usize], "{r:?}");
    /* the drain's lap is its own; BackDs keeps the lap around it */
    assert!(ns(&r, Step::BackDs) > 0 && ns(&r, Step::BackDs) < SLOW, "{r:?}");
}

/// A whole clear behind a queued draw opens a second job, so the draw that
/// carries it submits the queue from inside the dry run: BackFrame, not the
/// dry run's BackEmit.
#[test]
fn a_queue_submitted_by_the_dry_run_is_back_frames() {
    let _g = Gl::new(FS);
    draw("the first draw");
    // SAFETY: a current context.
    unsafe { glClear(GL_COLOR_BUFFER_BIT) };
    let kicks = osal_counts().0;
    let r = draw("the draw behind the clear");
    assert_eq!(osal_counts().0, kicks + 1, "the queue was submitted");
    assert_eq!(slow_steps(&r), [Step::BackFrame as usize], "{r:?}");
    assert_eq!(ns(&r, Step::BackEmit), 2 * TICK, "the dry run before and after the submit: {r:?}");
}

/// The tiled copy a textured draw makes of its texture is BackTextures.
#[test]
fn a_textured_draws_copy_is_back_textures() {
    let _g = Gl::new(FS_TEX);
    // SAFETY: a current context; the texels live through the upload.
    unsafe {
        let texels = vec![0u8; (W * W * 4) as usize];
        texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr() as *const c_void);
    }
    /* the frame's own allocations are made here, not below */
    draw("the first textured draw");
    // SAFETY: a current context; the texels live through the upload.
    unsafe {
        let texels = vec![0x80u8; (W * W * 4) as usize];
        texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr() as *const c_void);
    }
    SLOW_ALLOC.store(true, Ordering::Relaxed);
    let r = draw("the draw of a texture with no copy yet");
    assert_eq!(slow_steps(&r), [Step::BackTextures as usize], "{r:?}");
}
