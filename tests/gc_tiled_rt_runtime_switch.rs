// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000: the `gc_tiled_rt` test knob set at run time, after the context
//! came up and after frames were drawn with it off, takes effect for the
//! next scene, which then records the stream of a run that set the knob on
//! from the start.
//!
//! Why: the glmark2 image's one-boot A/B option
//! (CONFIG_GLMARK2_GC_TILED_RT_AB, driver/samples/zephyr/glmark2) runs the
//! scene list with `gc_debug_set_tiled_rt(0)` and then again after
//! `gc_debug_set_tiled_rt(1)`, in one context. Its on arm counts as the
//! knob-on image (CONFIG_GLMARK2_GC_TILED_RT, which sets the knob once after
//! the canvas came up) only if the switch leaves nothing of the off arm in
//! the on arm's streams. glmark2 scenes make their framebuffer objects in
//! their set-up and drop them in their tear-down, so each case here draws a
//! scene, switches, and draws a new scene.
//!
//! - `a_switch_after_a_window_frame_gives_the_knob_on_stream`: a window frame
//!   (which the knob does not change, gc_tiled_rt.rs case 4) knob off, then
//!   the knob on and a framebuffer-object frame; against a run with the knob
//!   on before the window frame. Both runs allocate the same, so the streams
//!   are compared word for word.
//! - `a_switch_after_a_torn_down_scene_gives_the_knob_on_stream`: glmark2's
//!   arm switch itself: a framebuffer-object scene drawn knob off and
//!   deleted, the knob on, the scene made again; against the same two scenes
//!   with the knob on from the start. The first scene allocates differently
//!   in the two runs (the knob-on one has a shadow), so the second scene's
//!   stream is compared with every GPU address written as (allocation in
//!   first-use order, offset, allocation size).
//!
//! The real GL core and Vivante back end over a stand-in OSAL (host memory,
//! the submitted streams kept), as tests/gc_tiled_rt.rs; no model of the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_tiled_rt_runtime_switch
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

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
use yakogl::vivante::backend::gc_debug_set_tiled_rt;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// One submitted stream, with the allocations live when it was submitted
/// (base, size).
struct Kick {
    words: Vec<u32>,
    live: Vec<(u64, usize)>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Kick>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests (the OSAL pointer, the back end and the knob are
/// process-global); holds whether the warm-up ran.
static SERIAL: Mutex<bool> = Mutex::new(false);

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
        if !m.impl_.is_null() {
            match p.allocs.remove(&m.gpu) {
                /* leaked, not freed: nothing still pointing at it reads freed memory */
                Some(a) => core::mem::forget(a.mem),
                None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
            }
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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
        let live = p.allocs.iter().map(|(g, a)| (*g, a.size)).collect();
        p.kicks.push(Kick { words, live });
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// `w` x `h` window context, the allocator restarted and the knob off when
/// the context is made (as in the glmark2 image: the knob is set after the
/// canvas came up). The knob is put back to off at the end.
fn on_gc7000<R>(w: u32, h: u32, case: impl FnOnce() -> R) -> R {
    gc_debug_set_tiled_rt(0);
    with_platform(|p| {
        p.bump.clear();
        p.kicks.clear();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* both cases below are about the knob switching the linear texture's
         * tiled shadow; an owned texture has no shadow and no knob */
        yakogl::vivante::owned::set_enabled(false);
        let c = yakogl::gl::context::gl_context_create(w, h);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    gc_debug_set_tiled_rt(0);
    let faults = with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
}

/* ---- the GL side ------------------------------------------------------------------- */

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

fn program() -> GLuint {
    const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.5, 0.25, 0.125, 1.0); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The objects of one framebuffer-object scene: glmark2 shadow's and
/// refract's shape, an RGBA8 texture with a DEPTH_COMPONENT16 renderbuffer.
struct FboScene {
    fb: GLuint,
    tex: GLuint,
    rb: GLuint,
}

/// A scene's set-up: the framebuffer object, bound.
fn fbo_setup(w: u32, h: u32) -> FboScene {
    let (mut tex, mut rb, mut fb) = (0, 0, 0);
    // SAFETY: plain GL calls; null texel data.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        let (fw, fh) = (w as GLsizei, h as GLsizei);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, fw, fh, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, fw, fh);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, fw, fh);
    }
    no_error("fbo set-up");
    FboScene { fb, tex, rb }
}

/// A scene's tear-down: back to the window, the objects deleted.
fn fbo_teardown(s: FboScene) {
    // SAFETY: plain GL calls on the names `fbo_setup` made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &s.fb);
        glDeleteRenderbuffers(1, &s.rb);
        glDeleteTextures(1, &s.tex);
    }
    no_error("fbo tear-down");
}

/// The program and the quad, with the depth test (LEQUAL).
fn draw_state() {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glUseProgram(program());
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
    }
    no_error("draw state");
}

/// One frame into what is bound: a depth clear, the quad, glFinish. Its
/// kicks.
fn frame(what: &str) -> Vec<Kick> {
    let k0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_DEPTH_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error(what);
    with_platform(|p| p.kicks.drain(k0..).collect())
}

/// The one kick of a frame.
fn one(mut kicks: Vec<Kick>, what: &str) -> Kick {
    assert_eq!(kicks.len(), 1, "{what}: one kick");
    kicks.pop().unwrap()
}

/* ---- what the tests read ----------------------------------------------------------- */

/// The value `reg` had at the stream's first draw (the LOAD_STATE walk of
/// tests/gc_tiled_rt.rs).
fn reg_at_draw(words: &[u32], reg: u32) -> u32 {
    let mut last = None;
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if base + 4 * k as u32 == reg {
                        last = words.get(i + 1 + k).copied();
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => break,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    last.unwrap_or_else(|| panic!("register 0x{reg:x} was not written before the draw"))
}

/// PE_LOGIC_OP's SINGLE_BUFFER at the first draw: 2 under a TILED shadow.
fn single_buffer(words: &[u32]) -> u32 {
    (reg_at_draw(words, GC_PE_LOGIC_OP) >> 8) & 3
}

/// The kick took the knob-on path: a TILED shadow and a super-tiled depth
/// with early depth.
fn assert_tiled(k: &Kick, what: &str) {
    assert_eq!(single_buffer(&k.words), 2, "{what}: no TILED shadow (SINGLE_BUFFER)");
    let d = reg_at_draw(&k.words, GC_PE_DEPTH_CONFIG);
    assert_ne!(d & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: depth not super-tiled");
    assert_ne!(d & GC_PE_DEPTH_EARLY_Z, 0, "{what}: no early depth");
}

/// A stream word, a GPU address written as where it points.
#[derive(Debug, PartialEq, Eq)]
enum Word {
    Data(u32),
    /// (allocation in the order the stream first names it, offset, size)
    At(usize, u64, usize),
}

/// The kick's words with every word that lies in an allocation live at the
/// submit written as `Word::At`: two streams that differ only in where the
/// allocator put things compare equal.
fn renamed(k: &Kick) -> Vec<Word> {
    let mut order: Vec<u64> = Vec::new();
    k.words
        .iter()
        .map(|&w| {
            let a = w as u64;
            match k.live.iter().rev().find(|(g, s)| a >= *g && a < *g + *s as u64) {
                Some(&(g, s)) => {
                    let n = order.iter().position(|x| *x == g).unwrap_or_else(|| {
                        order.push(g);
                        order.len() - 1
                    });
                    Word::At(n, a - g, s)
                }
                None => Word::Data(w),
            }
        })
        .collect()
}

/// The lock of [`SERIAL`], after one warm-up run in the process: the back
/// end's first run makes a page it keeps for the life of the process, so
/// only the runs after it hand out the same addresses.
fn serial() -> std::sync::MutexGuard<'static, bool> {
    let mut g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    if !*g {
        on_gc7000(64, 64, || {
            draw_state();
            let s = fbo_setup(64, 64);
            frame("warm-up");
            fbo_teardown(s);
        });
        *g = true;
    }
    g
}

/* ---- the cases --------------------------------------------------------------------- */

/// A window frame and then a framebuffer-object frame. `before`: the knob
/// before the window frame; `after`: the knob set between the two (None:
/// not touched).
fn window_then_fbo(before: bool, after: Option<bool>) -> (Kick, Kick) {
    on_gc7000(64, 64, || {
        gc_debug_set_tiled_rt(before as i32);
        draw_state();
        let win = one(frame("window frame"), "window frame");
        if let Some(on) = after {
            gc_debug_set_tiled_rt(on as i32);
        }
        let s = fbo_setup(64, 64);
        let fbo = one(frame("fbo frame"), "fbo frame");
        fbo_teardown(s);
        (win, fbo)
    })
}

/// Knob off at the context and through a window frame, then on: the next
/// scene's framebuffer-object frame records, word for word, the stream of
/// the run that set the knob on before the window frame; and not the
/// knob-off run's.
///
/// Deliberate break: latch the knob once per context (read it in gc_init or
/// at context creation) and the switched run's fbo frame is the knob-off
/// one: `assert_tiled` fails.
/// DELETE WITH THE TWIN (retire-twin2): owned storage off in this rig. The
/// case is the runtime knob moving a linear 2D texture's tiled shadow; with
/// owned on the texture is tiled whatever the knob says (the knob-off half
/// fails), so nothing of it is left to check.
#[test]
fn a_switch_after_a_window_frame_gives_the_knob_on_stream() {
    let _g = serial();
    let (win_sw, fbo_sw) = window_then_fbo(false, Some(true));
    let (win_on, fbo_on) = window_then_fbo(true, None);
    let (_, fbo_off) = window_then_fbo(false, None);
    assert_eq!(win_sw.words, win_on.words, "the window frame: the knob changed it");
    assert_tiled(&fbo_on, "knob on from the start");
    assert_tiled(&fbo_sw, "knob switched on");
    assert_eq!(fbo_sw.words, fbo_on.words, "the switched run's fbo frame is not the knob-on run's");
    assert_eq!(single_buffer(&fbo_off.words), 1, "knob off: the storage, linear");
    assert_ne!(fbo_sw.words, fbo_off.words, "the switch did not take effect");
}

/// Two framebuffer-object scenes (set-up, two frames, tear-down), the knob
/// as `first` in the first and on in the second. The second scene's kicks.
fn two_scenes(first: bool) -> Vec<Kick> {
    on_gc7000(64, 64, || {
        draw_state();
        gc_debug_set_tiled_rt(first as i32);
        let s = fbo_setup(64, 64);
        for f in 0..2 {
            one(frame(&format!("scene 1 frame {f}")), "scene 1");
        }
        fbo_teardown(s);
        gc_debug_set_tiled_rt(1);
        let s = fbo_setup(64, 64);
        let mut out = Vec::new();
        for f in 0..2 {
            out.push(one(frame(&format!("scene 2 frame {f}")), "scene 2"));
        }
        fbo_teardown(s);
        out
    })
}

/// glmark2's arm switch: a scene drawn knob off and torn down, the knob on,
/// the scene made again. Each frame of the second scene takes the shadow and
/// records the stream of the run that had the knob on in both scenes, up to
/// where the allocator put things (the first scene's shadow moves the bump
/// allocator in the knob-on run only).
/// DELETE WITH THE TWIN (retire-twin2): owned storage off in this rig. The
/// case is the runtime knob moving a linear 2D texture's tiled shadow; with
/// owned on the texture is tiled whatever the knob says (the knob-off half
/// fails), so nothing of it is left to check.
#[test]
fn a_switch_after_a_torn_down_scene_gives_the_knob_on_stream() {
    let _g = serial();
    let sw = two_scenes(false);
    let on = two_scenes(true);
    for f in 0..2 {
        assert_tiled(&sw[f], &format!("switched, scene 2 frame {f}"));
        assert_tiled(&on[f], &format!("knob on, scene 2 frame {f}"));
        assert_eq!(sw[f].words.len(), on[f].words.len(), "frame {f}: stream lengths");
        assert_eq!(renamed(&sw[f]), renamed(&on[f]), "frame {f}: the switched run's stream is not the knob-on run's");
    }
}
