// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 281 `loopstress` (driver/tools/pvrlab/gl_test_loopstress.inc):
//! on the GC7000UL the loop arm's vertex program has a backward branch and
//! the control arm's has none. The case asks on the board whether the GPU
//! hang of glmark2's [loop] scenes (issue #36745) needs a vertex loop; this
//! test is what makes its two arms an answer about that.
//!
//! The shaders are the case's own strings, read from the .inc file, and the
//! target, state and calls of a frame repeat `ls_arm`. The vertex program is
//! read from the memory the draw's own stream points the GPU at. The test
//! also holds the shape of a frame: one submit with one draw of 6144
//! vertices, whose swap waits for the frame before it and no other.
//!
//! Both back-end profiles of the part: the i.MX8MP's and, under
//! `vivante-imx8mn`, the i.MX 8M Nano's.
//!
//! How it runs: the real GL core and EGL and the real Vivante back end over
//! a stand-in OSAL that keeps every submitted stream (as
//! tests/gc_streams16.rs). The picture is the board's to check.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-imx8mn,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_loop_stress
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online --test gc_loop_stress
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::{decode, listing};
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The newest kick done: a kick completes when it is waited for.
    done: i64,
    /// Every fence waited for, in order.
    waits: Vec<i64>,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_init(_arg: *mut c_void) -> i32 {
    0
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
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a.mem),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The stream is kept and its fence raised; the kick runs until it is waited for.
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
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let words = words.to_vec();
        p.kicks.push(words);
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push(fence);
        p.done = p.done.max(fence);
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL, with a
/// pbuffer and an ES 2 context current, as `case_loopstress` makes them.
fn with_pbuffer<R>(case: impl FnOnce(EGLDisplay, EGLSurface) -> R) -> R {
    // SAFETY: EGL calls with live handles and EGL_NONE-terminated lists; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let none = core::ptr::null_mut();
        let dpy = eglGetDisplay(none);
        assert_eq!(eglInitialize(dpy, none as *mut EGLint, none as *mut EGLint), 1, "eglInitialize");
        let list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, EGLint) = (none, 0);
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a pbuffer config");
        let pb = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, none, [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, pb, pb, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
        eglSwapInterval(dpy, 0);
        let r = case(dpy, pb);
        eglMakeCurrent(dpy, none, none, none);
        eglTerminate(dpy);
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
        r
    }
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

/* ---- the case ---------------------------------------------------------------------- */

const VERTICES: u32 = 32 * 32 * 6;
const FRAMES: usize = 6;
const CASE: &str = include_str!("../driver/tools/pvrlab/gl_test_loopstress.inc");

/// The C string `static const char <name>[] = "..." "...";` of the case: one
/// literal a line, `\n` the only escape.
fn case_string(name: &str) -> String {
    let decl = format!("static const char {name}[] =\n");
    let body = &CASE[CASE.find(&decl).unwrap_or_else(|| panic!("no {name} in the case")) + decl.len()..];
    let mut out = String::new();
    for line in body.lines() {
        let line = line.trim();
        let last = line.ends_with(';');
        let literal = line.trim_end_matches(';');
        let literal = literal.strip_prefix('"').and_then(|l| l.strip_suffix('"')).expect("a string literal");
        let literal = literal.replace("\\n", "\n");
        assert!(!literal.contains('\\'), "an escape this reader does not know: {literal}");
        out += &literal;
        if last {
            break;
        }
    }
    out
}

/// One submitted stream: its draws' vertex counts and the state it loads.
fn parse(words: &[u32]) -> (Vec<u32>, BTreeMap<u32, u32>) {
    let (mut draws, mut state) = (Vec::new(), BTreeMap::new());
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                for k in 0..count {
                    state.insert((w & 0xffff) * 4 + 4 * k as u32, words[i + 1 + k]);
                }
                /* a header and its words, padded to an even number */
                i += (1 + count).next_multiple_of(2);
            }
            GC_OP_DRAW_INSTANCED => {
                draws.push(words[i + 1] & 0x00ff_ffff);
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    (draws, state)
}

/// The vertex program a stream's state points the GPU at.
fn vertex_program(state: &BTreeMap<u32, u32>) -> Vec<[u32; 4]> {
    let (at, n) = (u64::from(state[&GC_VS_INST_ADDR]), state[&GC_VS_HALTI5_RANGE_HIGH] as usize);
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=at).next_back().expect("the program's memory");
        let skip = (at - base) as usize / 16;
        a.mem
            .as_chunks::<2>()
            .0
            .iter()
            .skip(skip)
            .take(n)
            .map(|q| [q[0] as u32, (q[0] >> 32) as u32, q[1] as u32, (q[1] >> 32) as u32])
            .collect()
    })
}

/// The program's branches as (instruction, target), its listing printed.
fn branches(arm: &str, program: &[[u32; 4]]) -> Vec<(usize, usize)> {
    println!("{arm}: {} instructions", program.len());
    let mut out = Vec::new();
    for (i, dw) in program.iter().enumerate() {
        let ins = decode::decode_instr(dw).expect("decodes");
        let mut text = String::new();
        listing::instr_text(&mut text, i, &ins).expect("lists");
        println!("  {text}");
        if ins.op().name.starts_with("branch") {
            out.push((i, ins.get("TARGET").expect("a branch has a target") as usize));
        }
    }
    out
}

/// Draw `FRAMES` frames of an arm as `ls_arm` does, hold each frame's shape,
/// and return the vertex program's branches.
fn arm(dpy: EGLDisplay, pb: EGLSurface, name: &str, vs: &str) -> Vec<(usize, usize)> {
    let identity: [f32; 16] = core::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 });
    // SAFETY: plain GL calls with live pointers.
    let u_mvp = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &case_string(vs)));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &case_string("ls_fs")));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{name}: link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_passes".as_ptr()), 5);
        let a_pos = glGetAttribLocation(p, c"a_pos".as_ptr()) as GLuint;
        glVertexAttribPointer(a_pos, 3, GL_FLOAT, 0, 12, core::ptr::null());
        glEnableVertexAttribArray(a_pos);
        glFinish();
        glGetUniformLocation(p, c"u_mvp".as_ptr())
    };
    let refused = yakogl::vivante::backend::gc_refused_draws();
    let before = with_platform(|p| {
        p.kicks.clear();
        p.waits.clear();
        p.fence
    });
    for _ in 0..FRAMES {
        // SAFETY: as above; the surface is current.
        unsafe {
            glUniformMatrix4fv(u_mvp, 1, 0, identity.as_ptr());
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, VERTICES as GLsizei);
            assert_eq!(eglSwapBuffers(dpy, pb), 1, "{name}: swap");
        }
    }
    no_error(name);
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "{name}: no draw refused");
    let (kicks, waits) = with_platform(|p| (core::mem::take(&mut p.kicks), core::mem::take(&mut p.waits)));
    assert_eq!(kicks.len(), FRAMES, "{name}: one submit a frame");
    /* swap n waits for frame n - 1; the last frame still runs */
    let want: Vec<i64> = (1..FRAMES as i64).map(|n| before + n).collect();
    assert_eq!(waits, want, "{name}: each swap waits for the frame before it alone");
    let frames: Vec<_> = kicks.iter().map(|k| parse(k)).collect();
    for (draws, _) in &frames {
        assert_eq!(draws, &[VERTICES], "{name}: one draw a submit");
    }
    branches(name, &vertex_program(&frames[0].1))
}

#[test]
fn only_the_loop_arm_branches_backward() {
    let (looped, control) = with_pbuffer(|dpy, pb| {
        // SAFETY: plain GL calls; glBufferData copies the array.
        unsafe {
            let (mut tex, mut fbo, mut ds, mut vbo) = (0, 0, 0, 0);
            glGenRenderbuffers(1, &mut ds);
            glBindRenderbuffer(GL_RENDERBUFFER, ds);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 800, 600);
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            let none = core::ptr::null();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 800, 600, 0, GL_RGBA, GL_UNSIGNED_BYTE, none);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            let mesh = vec![0.0f32; VERTICES as usize * 3];
            let bytes = core::mem::size_of_val(mesh.as_slice()) as GLsizeiptr;
            glBufferData(GL_ARRAY_BUFFER, bytes, mesh.as_ptr() as *const c_void, GL_STATIC_DRAW);
            glViewport(0, 0, 800, 600);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
            glEnable(GL_CULL_FACE);
            glClearColor(0.0, 0.0, 0.0, 1.0);
        }
        no_error("the setup");
        (arm(dpy, pb, "loop", "ls_vs_loop"), arm(dpy, pb, "control", "ls_vs_control"))
    });
    let backward = |b: &[(usize, usize)]| b.iter().filter(|(at, to)| to <= at).count();
    assert!(backward(&looped) > 0, "the loop arm's vertex program loops: {looped:?}");
    assert_eq!(backward(&control), 0, "the control arm's vertex program does not: {control:?}");
}
