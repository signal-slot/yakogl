// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Vivante online compiler at `gl_MaxDrawBuffers` 4 through the GC knob
//! `gc_debug_set_draw_targets` (docs/notes/gc-mrt4-board-check.md sections
//! 1.3 and 3; plan #497, item gc-mrt4-shaderc-probe).
//!
//! `gl_MaxDrawBuffers` is baked when a shader compiles
//! (src/shaderc/online/lower.rs and reflect.rs read `draw_targets()`).
//! tests/es3_mrt4_gc.rs proves the stream under the stand-in
//! `backend::HOST_DRAW_TARGETS`; this file leaves that unset and uses the
//! library knob the i.MX8MP gl_test image calls, and pins, through the GL API
//! on the Vivante back end with a stand-in OSAL that keeps every stream:
//!
//! - the build's own count is 4 (`backend::DRAW_TARGETS`, flipped after the
//!   Armadillo-X2 knob runs), so `gc_debug_set_draw_targets(4)` changes
//!   nothing; after it a fragment shader with
//!   `layout(location = 3) out vec4` and one reading `gl_MaxDrawBuffers`
//!   compile and link, `gl_MaxDrawBuffers` is 4, and a four-target draw on four
//!   RGBA8 attachments writes PS_OUTPUT_REG with byte 3 naming its own output
//!   register and PS_CONTROL's RT_COUNT(3) (note section 1.3);
//! - a program compiled under a knob of 3 keeps that limit (location 3 is
//!   refused at link) and the same text compiled after a knob of 4 is
//!   accepted: the setter's "set before compiling";
//! - knob 0 restores the build's 4.
//!
//! ```text
//! cargo test --test gc_mrt4_knob_compile --features host-test,gpu-vivante,shaderc-online,test-knobs
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "test-knobs",
    not(feature = "report-es2")
))]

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
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::debug::gc_debug_set_draw_targets;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every stream kept -------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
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
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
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
/// 64x64 context. `HOST_DRAW_TARGETS` stays unset; the knob is the case's.
/// The knob is put back to 0 whatever happens.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(yakogl::backend::HOST_DRAW_TARGETS.load(core::sync::atomic::Ordering::Relaxed), 0);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    gc_debug_set_draw_targets(0);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_int_rt_mrt_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}
fn renderbuffer(internal: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, SIZE as GLsizei, SIZE as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage(0x{internal:x})");
    rb
}

/// A framebuffer with a renderbuffer of each of `formats` at colour
/// attachments 0.., and `bufs` as its draw buffers.
fn framebuffer(formats: &[GLenum], bufs: &[GLenum]) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, &f) in formats.iter().enumerate() {
            let rb = renderbuffer(f);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
}

const A: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The register writes of the streams kicked since `mark`.
fn since(mark: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[mark..].iter().flat_map(|k| writes(k)).collect())
}

/// Finish, and the number of streams kicked so far.
fn mark() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// Draw the quad with `fs` over the whole target, finish, and return the GL
/// error and the register writes of the streams kicked.
fn draw(fs: &str, blend: bool) -> (GLenum, Vec<(u32, u32)>) {
    let m = mark();
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glUseProgram(try_program(fs).expect("program"));
        if blend {
            glEnable(GL_BLEND);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        } else {
            glDisable(GL_BLEND);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glGetError()
    };
    let w = {
        mark();
        since(m)
    };
    (e, w)
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// A fragment shader writing one output a target, `types[i]` its GLSL type.
/// Byte `k` of PS_OUTPUT_REG: the register hardware target `k` reads.
fn out_reg(w: &[(u32, u32)], k: u32) -> u32 {
    (last(w, GC_PS_OUTPUT_REG).expect("PS_OUTPUT_REG is written") >> (8 * k)) & 0xff
}

const SIZE: u32 = 16;

fn rt_count(w: &[(u32, u32)]) -> u32 {
    (last(w, GC_PS_CONTROL).expect("PS_CONTROL is written") >> 8) & 0x7
}

/// A fragment shader writing one output a target.
fn fs_outputs(types: &[&str]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\n");
    for (i, t) in types.iter().enumerate() {
        s += &format!("layout(location = {i}) out {t} o{i};\n");
    }
    s += "void main() {\n";
    for i in 0..types.len() {
        s += &format!("  o{i} = vec4(0.{}, 0.5, 0.25, 0.75);\n", i + 1);
    }
    s + "}\n"
}

/// Compile `fs` with the fixed vertex shader and link; `Err` carries which
/// step refused (the compile or the link) with the info log.
fn try_program(fs: &str) -> Result<GLuint, String> {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = CString::new(fs).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source each.
    unsafe {
        let p = glCreateProgram();
        for (ty, text) in [(GL_VERTEX_SHADER, CString::new(VS).unwrap()), (GL_FRAGMENT_SHADER, fs)] {
            let s = glCreateShader(ty);
            let src: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, src.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            if ok != 1 {
                return Err(format!("compile of {text:?} refused"));
            }
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            return Err("link refused".into());
        }
        Ok(p)
    }
}

fn four_outputs() -> String {
    fs_outputs(&["vec4"; 4])
}

fn max_draw_buffers() -> GLint {
    let mut v: GLint = -1;
    // SAFETY: a plain GL call.
    unsafe { glGetIntegerv(GL_MAX_DRAW_BUFFERS, &mut v) };
    v
}

/// A shader whose colour is one the compiler folds from `gl_MaxDrawBuffers`.
const READS_LIMIT: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
    void main() { o = vec4(float(gl_MaxDrawBuffers) / 4.0, 0.0, 0.0, 1.0); }\n";

/* ---- the tests -------------------------------------------------------------- */

/// With the knob at 4: location 3 and `gl_MaxDrawBuffers` both compile and
/// link, the limit is 4, and a four-target draw names its own fourth register.
#[test]
fn knob_4_compiles_location_3_and_draws_four_targets() {
    on_gc7000(|| {
        assert_eq!(gc_debug_set_draw_targets(4), 4, "the build's default is 4");
        assert_eq!(max_draw_buffers(), 4);
        try_program(READS_LIMIT).expect("a shader reading gl_MaxDrawBuffers");
        try_program(&four_outputs()).expect("layout(location = 3) out vec4");
        assert_eq!(err(), GL_NO_ERROR);
        framebuffer(&[GL_RGBA8; 4], &A);
        let (e, w) = draw(&four_outputs(), false);
        assert_eq!(e, GL_NO_ERROR, "the draw is accepted");
        assert_eq!(rt_count(&w), 3, "RT_COUNT(3): four targets");
        let regs: Vec<u32> = (0..4).map(|k| out_reg(&w, k)).collect();
        assert!(regs.windows(2).all(|p| p[0] < p[1]), "byte 3 is its own register, not RT0's: {regs:?}");
    });
}

/// A program compiled at a knob of 3 keeps that limit: "set before
/// compiling". Its location 3 is refused at link (or compile); the same text
/// compiled after the knob is raised to 4 is accepted.
#[test]
fn a_program_compiled_before_the_knob_keeps_the_old_limit() {
    on_gc7000(|| {
        assert_eq!(gc_debug_set_draw_targets(3), 4, "the build's default is 4");
        let before = try_program(&four_outputs());
        assert!(before.is_err(), "location 3 is out of range at 3 targets");
        gc_debug_set_draw_targets(4);
        assert!(try_program(&four_outputs()).is_ok(), "the same text after the knob");
    });
}

/// Knob 0 restores the build's 4: the limit and location 3 compiling again.
#[test]
fn knob_0_restores_four() {
    on_gc7000(|| {
        gc_debug_set_draw_targets(3);
        assert_eq!(max_draw_buffers(), 3);
        assert!(try_program(&four_outputs()).is_err(), "location 3 refused at 3 targets");
        assert_eq!(gc_debug_set_draw_targets(0), 3, "the previous count is returned");
        assert_eq!(max_draw_buffers(), 4);
        try_program(&four_outputs()).expect("location 3 accepted again");
        try_program(READS_LIMIT).expect("a shader reading gl_MaxDrawBuffers at 4");
    });
}
