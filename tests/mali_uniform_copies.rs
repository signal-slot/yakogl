// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali reads a draw's uniforms from the program's host arrays alone
//! (`YakoglBackend::uniforms_host_only`), so the GL core writes no copy of
//! them into the program's GPU memory, which the boards map uncached.
//!
//! The real back end runs over a mock of its OSAL that knows every GPU
//! buffer and counts the cache flushes. Each draw is made twice with other
//! values: with the back end's table, and with one that asks for the copy
//! (the table until 2026-12-30). With its own the values are in GPU memory
//! where the draw's frame has them for the GPU; the other adds one copy of
//! each stage's block, which nobody reads, and its flush.
//!
//! The arch-7 path (the Mali-G31) has the same test over its mock:
//! tools/mali/panfrost/tests/gl_uniform_copies.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_uniform_copies
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Mutex;
use yakogl::backend::{self, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::mali::backend::yakogl_backend_mali;
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

/// Buffers made so far: each one's GPU VA is its number times 16 MiB, far
/// from any CPU address. Nothing is given back (a few MiB for the run).
static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// The memory of each, as the CPU sees it.
static MEMORY: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
/// Cache flushes of GPU memory, and their bytes.
static FLUSHES: Mutex<(usize, usize)> = Mutex::new((0, 0));
/// Kicks submitted, each its fence.
static FENCES: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    MEMORY.lock().unwrap().push((cpu as usize, size));
    *out = OsalGpuMem { cpu, gpu: 0x40_0000_0000 + n * (16 << 20), phys: 0, size, impl_: n as *mut c_void };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_flush(cpu: *mut c_void, n: usize) {
    let mut f = FLUSHES.lock().unwrap();
    /* the flushes of GPU memory alone */
    if MEMORY.lock().unwrap().iter().any(|(at, len)| (*at..at + len).contains(&(cpu as usize))) {
        *f = (f.0 + 1, f.1 + n);
    }
}
unsafe extern "C" fn m_invd(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        _ => return -ENOTSUP,
    }
    0
}

/// The OSAL's log hook: the library only calls it as `log("%s", line)`, so a
/// two-pointer function takes its place (the same calling convention for
/// these arguments).
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    eprintln!("osal log: {}", core::ffi::CStr::from_ptr(line).to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_flush),
    cache_invd: Some(m_invd),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`.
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

fn compile(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile of {ty:#x}");
        s
    }
}

/// A default block in each stage, and a uniform block in each.
const VS: &str = "#version 300 es
uniform vec4 off;
layout(std140) uniform Vb { vec4 more; };
out vec4 seen;
void main() { gl_Position = off + vec4(float(gl_VertexID)); seen = off + more; gl_PointSize = 1.0; }
";
const FS: &str = "#version 300 es
precision highp float;
uniform vec4 tint;
layout(std140) uniform Fb { vec4 light; };
in vec4 seen;
out vec4 c;
void main() { c = tint * light + seen; }
";

/// How many times the words `v` are in GPU memory, one after the other.
fn words(v: &[f32]) -> usize {
    let v: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    let all = MEMORY.lock().unwrap();
    let count = |&(at, len): &(usize, usize)| {
        // SAFETY: a leaked buffer of `m_alloc`; nothing writes it meanwhile.
        let b = unsafe { core::slice::from_raw_parts(at as *const u8, len) };
        b.as_chunks::<4>().0.iter().enumerate().filter(|(i, _)| b[4 * i..].starts_with(&v)).count()
    };
    all.iter().map(count).sum()
}

/// The values of one draw, unlike any other draw's.
fn values(k: usize) -> [[f32; 4]; 4] {
    core::array::from_fn(|u| core::array::from_fn(|c| 1000.0 * k as f32 + 100.0 * u as f32 + c as f32 + 0.5))
}

/// A draw with [`values`]`(k)`: the times each of them is in GPU memory
/// (the two default blocks', then the two uniform blocks'), and what the
/// draw flushed.
unsafe fn draw(p: GLuint, buffers: [GLuint; 2], k: usize) -> ([usize; 4], (usize, usize)) {
    let v = values(k);
    glUniform4fv(glGetUniformLocation(p, c"off".as_ptr()), 1, v[0].as_ptr());
    glUniform4fv(glGetUniformLocation(p, c"tint".as_ptr()), 1, v[1].as_ptr());
    for (b, v) in buffers.iter().zip(&v[2..]) {
        glBindBuffer(GL_UNIFORM_BUFFER, *b);
        glBufferSubData(GL_UNIFORM_BUFFER, 0, 16, v.as_ptr().cast());
    }
    let before = *FLUSHES.lock().unwrap();
    glDrawArrays(GL_POINTS, 0, 1);
    let after = *FLUSHES.lock().unwrap();
    assert_eq!(glGetError(), GL_NO_ERROR, "draw {k}");
    /* every word of them is there for the GPU, whatever its order */
    assert!(v.as_flattened().iter().all(|w| words(&[*w]) != 0), "draw {k}");
    (v.map(|v| words(&v)), (after.0 - before.0, after.1 - before.1))
}

#[test]
fn a_draw_s_uniforms_are_in_gpu_memory_where_the_frame_has_them_and_nowhere_else() {
    backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
    // SAFETY: static tables and one context; this is the only test of the
    // file. Every array outlives its call.
    unsafe {
        osal_set_ops(&OSAL);
        backend::g_backend = &yakogl_backend_mali;
        assert_eq!(yakogl::mali::backend::mali_init(), 0);
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        let (mut fb, mut rb) = (0, 0);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);

        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, VS));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, FS));
        glTransformFeedbackVaryings(p, 1, [c"seen".as_ptr()].as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        glUseProgram(p);
        glViewport(0, 0, 64, 64);
        let mut buffers = [0; 2];
        glGenBuffers(2, buffers.as_mut_ptr());
        for (i, (b, name)) in buffers.iter().zip([c"Vb", c"Fb"]).enumerate() {
            glBindBuffer(GL_UNIFORM_BUFFER, *b);
            glBufferData(GL_UNIFORM_BUFFER, 16, core::ptr::null(), GL_DYNAMIC_DRAW);
            glBindBufferBase(GL_UNIFORM_BUFFER, i as GLuint, *b);
            glUniformBlockBinding(p, glGetUniformBlockIndex(p, name.as_ptr()), i as GLuint);
        }
        glClear(GL_COLOR_BUFFER_BIT);
        assert_eq!(glGetError(), GL_NO_ERROR, "set-up");
        let refused = backend::draws_refused();

        /* the frame's first draw opens it */
        draw(p, buffers, 4);
        let uploads = uniform_uploads();
        let (own, own_flushes) = draw(p, buffers, 1);
        assert_eq!(uniform_uploads(), uploads, "the GL core copied the uniforms");
        /* the Mali's table, but for the copy */
        let mut copying: YakoglBackend = core::ptr::read(&yakogl_backend_mali);
        copying.uniforms_host_only = false;
        backend::g_backend = Box::leak(Box::new(copying));
        let (with_copy, copy_flushes) = draw(p, buffers, 2);
        backend::g_backend = &yakogl_backend_mali;
        eprintln!(
            "in GPU memory {own:?} times, {with_copy:?} with the copy; flushes {own_flushes:?}, {copy_flushes:?}"
        );
        assert_eq!(with_copy, own.map(|n| n + 1), "the copy that nothing reads");
        /* one flush a stage; `off` and `more`, `tint` and `light` */
        assert_eq!((own_flushes, copy_flushes), ((0, 0), (2, 64)));

        /* transform feedback runs the vertex shader on the CPU with the
         * same words */
        let mut out = 0;
        glGenBuffers(1, &mut out);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, out);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, core::ptr::null(), GL_DYNAMIC_READ);
        glBeginTransformFeedback(GL_POINTS);
        draw(p, buffers, 3);
        glEndTransformFeedback();
        let at = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 16, GL_MAP_READ_BIT);
        assert_eq!(glGetError(), GL_NO_ERROR, "transform feedback");
        let v = values(3);
        let sum: [f32; 4] = core::array::from_fn(|c| v[0][c] + v[2][c]);
        assert_eq!(*at.cast::<[f32; 4]>(), sum, "the captured varying");
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
        assert_eq!(backend::draws_refused(), refused, "a draw was refused");
    }
}
