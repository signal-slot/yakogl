// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glLinkProgram on the Mali of a pair whose fragment shader uses a varying
//! the vertex shader never declares: a link error whose info log names the
//! varying (GLSL ES 1.00 section 4.3.5), not a compiler refusal. A varying
//! the fragment shader only declares needs no vertex declaration.
//!
//! The pairs are dEQP's support probes (`gluContextInfo.cpp`,
//! `ES2ContextInfo`), which it links before the loop cases
//! (dEQP-GLES2.functional.shaders.loops, issue #35866): their vertex shader
//! declares no `v_color`.
//!
//! So too when the vertex shader writes another varying as a constant: the
//! link compiles the fragment shader with the constant folded in before it
//! links, and a refusal of that compile does not come before the link error.
//!
//! Nor does a refusal that waited for the link: with no constant to fold,
//! glCompileShader takes a fragment shader whose operand form the program
//! may yet change, and the vertex shader's build refuses it. A pair the
//! link rules reject is their link error there too.
//!
//! The old walks (`mali-old-walks`) refuse dEQP's dynamic-loop probe at
//! glCompileShader: there that pair has no program.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_link_missing_varying
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use yakogl::backend;
use yakogl::gl::consts::*;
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
/// Kicks submitted, each its fence.
static FENCES: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    *out = OsalGpuMem { cpu, gpu: 0x40_0000_0000 + n * (16 << 20), phys: 0, size, impl_: n as *mut c_void };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_flush(_cpu: *mut c_void, _n: usize) {}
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

/// The shader object, and its COMPILE_STATUS.
fn try_compile(ty: GLenum, text: &str) -> (GLuint, bool) {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        (s, ok == 1)
    }
}

fn compile(ty: GLenum, text: &str) -> GLuint {
    let (s, ok) = try_compile(ty, text);
    assert!(ok, "compile of {text:?}");
    s
}

/// LINK_STATUS and the info log of the pair.
fn link(vs: &str, fs: &str) -> (GLint, String) {
    let (vs, fs) = (compile(GL_VERTEX_SHADER, vs), compile(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls; the log buffer is of the announced size.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetProgramInfoLog(p, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR);
        (ok, core::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned())
    }
}

/* dEQP's `s_defaultVertexShader` and `s_defaultFragmentShader` */
const VS: &str = "attribute highp vec4 a_position;\nvoid main (void) { gl_Position = a_position; }\n";

/* `s_fragmentHighPrecisionSupported` */
const HIGHP: &str = "varying highp vec4 v_color;
void main (void) {
    highp float tmp = v_color.r;
    gl_FragColor = v_color;
}
";
/* `s_fragmentUniformLoopsSupported` */
const UNIFORM_LOOPS: &str = "varying mediump vec4 v_color;
uniform int u_numIters;
void main (void) {
    gl_FragColor = v_color;
    for (int i = 0; i < u_numIters; i++)
        gl_FragColor += vec4(0.1);
}
";
/* `s_fragmentDynamicLoopsSupported` */
const DYNAMIC_LOOPS: &str = "varying mediump vec4 v_color;
uniform mediump float a, b;
void main (void) {
    gl_FragColor = v_color;
    int numIters = a < b ? int(3.0*b) : int(v_color.x);
    for (int i = 0; i < numIters; i++)
        gl_FragColor += vec4(0.1);
}
";
/* declared, never used */
const UNUSED: &str = "precision mediump float;
varying vec4 v_color;
uniform vec4 u;
void main (void) { gl_FragColor = u; }
";

/* `v_c` is constant in the vertex shader; `v_color` is not declared there.
 * The fragment shader with `v_c` folded in is refused, each for another
 * reason */
const CONSTANT_VS: &str = "attribute highp vec4 a_position;
varying mediump vec4 v_c;
void main (void) {
    v_c = vec4(0.5, -1.0, 0.0, 2.0);
    gl_Position = a_position;
}
";
const FOLDED_DOT: &str = "precision mediump float;
varying vec4 v_c;
varying vec4 v_color;
uniform vec4 u;
void main (void) {
    gl_FragColor = vec4(dot(v_c, u), v_c.yzw);
    gl_FragColor += v_color;
}
";
const FOLDED_SQRT: &str = "precision mediump float;
varying vec4 v_c;
varying vec4 v_color;
uniform vec4 u;
void main (void) {
    gl_FragColor = sqrt(v_c) * u;
    gl_FragColor += v_color;
}
";

/* `f` is no constant and `v_color` is not declared: the fragment shader's
 * sum, a lane alone first, is a form that waits for the link */
const LANE_VS: &str = "attribute highp vec4 a_position;
attribute mediump float a;
varying mediump float f;
void main (void) {
    f = a;
    gl_Position = a_position;
}
";
const FORM_AT_LINK: &str = "precision mediump float;
varying float f;
varying vec4 v_color;
void main (void) {
    gl_FragColor = f + v_color;
}
";

#[test]
fn an_undeclared_varying_is_a_link_error_only_when_used() {
    // SAFETY: static tables and one context; this is the only test of the
    // file.
    unsafe {
        osal_set_ops(&OSAL);
        backend::g_backend = &yakogl_backend_mali;
        assert_eq!(yakogl::mali::backend::mali_init(), 0);
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
    }
    let mut wrong = Vec::new();
    for (what, vs, fs) in [
        ("highp", VS, HIGHP),
        ("uniform loops", VS, UNIFORM_LOOPS),
        ("dynamic loops", VS, DYNAMIC_LOOPS),
        ("folded dot", CONSTANT_VS, FOLDED_DOT),
        ("folded sqrt", CONSTANT_VS, FOLDED_SQRT),
        ("form at link", LANE_VS, FORM_AT_LINK),
    ] {
        if cfg!(feature = "mali-old-walks") && fs == DYNAMIC_LOOPS && !try_compile(GL_FRAGMENT_SHADER, fs).1 {
            continue;
        }
        let (ok, log) = link(vs, fs);
        let named = log.contains("fragment varying 'v_color' is not declared in the vertex shader");
        if ok != 0 || !named || log.contains("not lowered") {
            wrong.push(format!("{what}: LINK_STATUS {ok}: {log}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let (ok, log) = link(VS, UNUSED);
    assert_eq!(ok, 1, "declared and not used: {log}");
}
