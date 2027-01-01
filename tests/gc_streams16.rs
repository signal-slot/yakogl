// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 278 `streams16` (driver/tools/pvrlab/gl_test_streams16.inc):
//! on the GC7000UL both of its draws emit 16 vertex streams. The case asks
//! whether the i.MX 8M Nano's GPU, which reports 8 streams, draws right with
//! 16 (docs/notes/imx8mn-gc-differences.md, 4.2); this test is what makes the
//! board's answer one about 16 streams.
//!
//! The shaders are the case's own two strings, read from the .inc file; the
//! buffers, strides, constants and calls repeat `case_streams16`. Each draw's
//! submitted stream must load 16 vertex elements on 16 different streams, and
//! each of the 16 streams its base address and stride.
//!
//! Streams of both back-end profiles of the part: the i.MX8MP's and, under
//! `vivante-imx8mn`, the i.MX 8M Nano's.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_divisor_many.rs).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-imx8mn,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_streams16
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online --test gc_streams16
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glClear, glClearColor, glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{
    glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttrib4fv, glVertexAttribPointer,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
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
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end, the state cache and
/// `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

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

/// The stream is kept and its fence raised; every kick completes at once.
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

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context. The stand-in starts empty and hands out the same
/// addresses as at the last start (the memory of earlier cases is leaked,
/// not reused), so two runs of one GL sequence get the same streams.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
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

/// The streams submitted since the last call.
fn take_kicks() -> Vec<Vec<u32>> {
    with_platform(|p| core::mem::take(&mut p.kicks))
}

/* ---- the case ---------------------------------------------------------------------- */

const N: usize = 16;
const VERTICES: usize = N * 6;
const CASE: &str = include_str!("../driver/tools/pvrlab/gl_test_streams16.inc");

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

/// `s16_code`: cell k's colour.
fn code(k: usize) -> [f32; 4] {
    [17 * ((5 * k) % 16), 17 * k, 17 * (15 - k), 255].map(|c| c as f32 / 255.0)
}

/// `s16_fill`: attribute k's buffer, (4 + k) floats a vertex.
fn buffer(k: usize) -> Vec<f32> {
    const CORNER: [[usize; 2]; 6] = [[0, 0], [1, 0], [0, 1], [0, 1], [1, 0], [1, 1]];
    let step = 4 + k;
    let mut data = vec![1.0f32; VERTICES * step];
    for (v, p) in data.chunks_mut(step).enumerate() {
        let cell = v / 6;
        if k == 0 {
            p[0] = -1.0 + 0.5 * (cell % 4 + CORNER[v % 6][0]) as f32;
            p[1] = -1.0 + 0.5 * (cell / 4 + CORNER[v % 6][1]) as f32;
            p[2] = cell as f32;
        } else if cell == k {
            p[..4].copy_from_slice(&code(k));
        }
    }
    data
}

/// What one DRAW_INSTANCED of the case's 96 vertices was given.
#[derive(Debug)]
struct Draw {
    /// the stream each loaded vertex element reads
    element_stream: Vec<u32>,
    base: Vec<u32>,
    stride: Vec<u32>,
}

/// The case's draws in `kicks`, each with the vertex elements and streams
/// loaded in its own submitted stream (u32::MAX: not written there). A clear
/// drawn as a quad has fewer vertices and is not one of them.
fn case_draws(kicks: &[Vec<u32>]) -> Vec<Draw> {
    let mut draws = Vec::new();
    for words in kicks {
        let mut state = BTreeMap::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for k in 0..count {
                        state.insert(base + 4 * k as u32, words[i + 1 + k]);
                    }
                    /* a header and its words, padded to an even number */
                    i += (1 + count).next_multiple_of(2);
                }
                GC_OP_DRAW_INSTANCED => {
                    if words[i + 1] & 0x00ff_ffff == VERTICES as u32 {
                        let read = |f: fn(u32) -> u32| -> Vec<u32> {
                            (0..N as u32).map(|s| state.get(&f(s)).copied().unwrap_or(u32::MAX)).collect()
                        };
                        draws.push(Draw {
                            element_stream: read(nfe_generic_attrib_config0)
                                .into_iter()
                                .map(|c| if c == u32::MAX { c } else { (c >> 8) & 0xf })
                                .collect(),
                            base: read(nfe_vertex_streams_base_addr),
                            stride: read(nfe_vertex_streams_control),
                        });
                    }
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    draws
}

fn sixteen_streams(d: &Draw, what: &str) {
    let mut read = d.element_stream.clone();
    read.sort_unstable();
    assert_eq!(read, (0..N as u32).collect::<Vec<_>>(), "{what}: 16 elements on 16 different streams");
    let mut base = d.base.clone();
    base.sort_unstable();
    base.dedup();
    assert_eq!(base.len(), N, "{what}: every stream has an address of its own: {:x?}", d.base);
    assert!(!base.contains(&u32::MAX) && !base.contains(&0), "{what}: an address is missing: {:x?}", d.base);
}

/// The stride loaded for the stream that element `k` (attribute k) reads.
fn stride_of(d: &Draw, k: usize) -> u32 {
    d.stride[d.element_stream[k] as usize]
}

#[test]
fn both_draws_of_the_case_emit_16_streams() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(yakogl::vivante::state::GC_MAX_VERTEX_ELEMENTS, N, "the profile's stream count");
    let kicks = with_backend(|| {
        // SAFETY: plain GL calls; glBufferData copies each array.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, &case_string("s16_vs")));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, &case_string("s16_fs")));
            for k in 0..N {
                let name = CString::new(if k == 0 { "a_pos".to_string() } else { format!("a{k}") }).unwrap();
                glBindAttribLocation(p, k as GLuint, name.as_ptr());
            }
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            glUseProgram(p);

            for k in 0..N {
                let data = buffer(k);
                let mut vbo: GLuint = 0;
                glGenBuffers(1, &mut vbo);
                glBindBuffer(GL_ARRAY_BUFFER, vbo);
                glBufferData(
                    GL_ARRAY_BUFFER,
                    core::mem::size_of_val(data.as_slice()) as GLsizeiptr,
                    data.as_ptr() as *const c_void,
                    GL_STATIC_DRAW,
                );
                let stride = ((4 + k) * 4) as GLsizei;
                glVertexAttribPointer(k as GLuint, 4, GL_FLOAT, 0, stride, core::ptr::null());
                glEnableVertexAttribArray(k as GLuint);
            }
            glViewport(0, 0, 64, 64);
            glClearColor(0.0, 0.0, 0.0, 0.0);
        }
        no_error("the setup");
        let _ = take_kicks();
        let refused = yakogl::vivante::backend::gc_refused_draws();
        // SAFETY: plain GL calls on the bound arrays and constant values.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, VERTICES as GLsizei);
            glFinish();
            for k in 1..N {
                glDisableVertexAttribArray(k as GLuint);
                glVertexAttrib4fv(k as GLuint, code(k).as_ptr());
            }
            glClear(GL_COLOR_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, VERTICES as GLsizei);
            glFinish();
        }
        no_error("the draws");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws().wrapping_sub(refused), 0, "no draw refused");
        take_kicks()
    });
    let draws = case_draws(&kicks);
    assert_eq!(draws.len(), 2, "the case's two draws");

    let (buffers, constants) = (&draws[0], &draws[1]);
    sixteen_streams(buffers, "buffers");
    sixteen_streams(constants, "constants");
    for k in 0..N {
        assert_eq!(stride_of(buffers, k), 16 + 4 * k as u32, "buffers: attribute {k} is fetched in place");
        let want = if k == 0 { 16 } else { 0 };
        assert_eq!(stride_of(constants, k), want, "constants: attribute {k}");
    }
}
