// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vivante: which arrays of a buffer object share a vertex stream. A GC vertex
//! stream has one base address, one stride and one divisor word, and an
//! element an 8-bit START in it. `build_vertex_input` in
//! src/vivante/backend.rs puts arrays interleaved in ONE buffer into one
//! stream; the tests hold:
//!
//! * two arrays of one stride and divisor are one stream: its base is the
//!   lower array's address, START the distance from it, whichever attribute
//!   comes first, and END / NONCONSECUTIVE follow etnaviv's run rule;
//! * arrays that differ in divisor, stride or buffer, that lie a stride or
//!   more apart, whose START + size would pass 255, or that are not whole
//!   dwords apart keep a stream each, every element at START 0;
//! * merged or not, an element is read from the same address;
//! * a buffer whose last vertex ends with its last element is drawn from one
//!   stream, and one byte less is refused, as with a stream each;
//! * the instances are ONE DRAW_INSTANCED.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_stream_divisor.rs).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-st,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_divisor_shared
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test gc_divisor_shared
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArraysInstanced;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribDivisor, glVertexAttribPointer};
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

/// A linked program of `vs` and `fs`, attribute `p` at 0, `q` at 1 and `r` at 2.
fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glBindAttribLocation(p, 1, c"q".as_ptr());
        glBindAttribLocation(p, 2, c"r".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// The streams submitted since the last call.
fn take_kicks() -> Vec<Vec<u32>> {
    with_platform(|p| core::mem::take(&mut p.kicks))
}

/* ---- the cases --------------------------------------------------------------------- */

const VS: &str = "attribute vec4 p;\nattribute vec4 q;\nattribute vec4 r;\nvarying vec4 v;\n\
                  void main() { v = q + r; gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";

/// The attributes of the program, and the most streams a draw here has.
const N: usize = 3;
/// A stream register no kick wrote.
const UNSET: u32 = u32::MAX;

/// One enabled array: buffer 0 or 1, components, type, stride, offset, divisor.
#[derive(Clone, Copy)]
struct Array {
    buffer: usize,
    size: GLint,
    ty: GLenum,
    stride: GLsizei,
    offset: usize,
    divisor: GLuint,
}

/// A vec4 of floats in buffer 0, per vertex.
fn vec4(stride: GLsizei, offset: usize) -> Array {
    Array { buffer: 0, size: 4, ty: GL_FLOAT, stride, offset, divisor: 0 }
}

/// The front-end state as loaded by the end of a kick set.
#[derive(Debug)]
struct Fe {
    base: [u32; N],
    control: [u32; N],
    divisor: [u32; N],
    cfg0: [u32; N],
    cfg1: [u32; N],
    /// the instance counts of every DRAW_INSTANCED
    counts: Vec<u32>,
}

impl Fe {
    /// How many streams were given a base.
    fn streams(&self) -> usize {
        self.base.iter().filter(|&&b| b != UNSET).count()
    }
    fn stream(&self, k: usize) -> usize {
        (self.cfg0[k] >> 8 & 0xf) as usize
    }
    fn start(&self, k: usize) -> u32 {
        self.cfg0[k] >> 16 & 0xff
    }
    /// Where element `k` of vertex 0 is read.
    fn address(&self, k: usize) -> u32 {
        self.base[self.stream(k)] + self.start(k)
    }
    /// Element `k` as (stream, START, END, NONCONSECUTIVE).
    fn elem(&self, k: usize) -> (usize, u32, u32, bool) {
        (self.stream(k), self.start(k), self.cfg1[k] & 0xff, self.cfg1[k] & GC_ATTRIB_NONCONSECUTIVE != 0)
    }
}

fn front_end(kicks: &[Vec<u32>]) -> Fe {
    let mut fe =
        Fe { base: [UNSET; N], control: [UNSET; N], divisor: [UNSET; N], cfg0: [0; N], cfg1: [0; N], counts: vec![] };
    for words in kicks {
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for k in 0..count {
                        let r = base + 4 * k as u32;
                        let v = words[i + 1 + k];
                        for s in 0..N as u32 {
                            let u = s as usize;
                            if r == nfe_vertex_streams_base_addr(s) {
                                fe.base[u] = v;
                            } else if r == nfe_vertex_streams_control(s) {
                                fe.control[u] = v;
                            } else if r == nfe_vertex_streams_vertex_divisor(s) {
                                fe.divisor[u] = v;
                            } else if r == nfe_generic_attrib_config0(s) {
                                fe.cfg0[u] = v;
                            } else if r == nfe_generic_attrib_config1(s) {
                                fe.cfg1[u] = v;
                            }
                        }
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    fe.counts.push(w & 0xffff);
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    fe
}

/// Draw three vertices, four instances, of `arrays` (attribute k is array k)
/// out of two buffers of `bytes` bytes, in a fresh context: the GL error and
/// what the front end was given. An attribute past `arrays` is not in the
/// program.
fn draw(arrays: &[Array], bytes: usize) -> (GLenum, Fe) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_backend(|| {
        let vs =
            if arrays.len() < N { VS.replace("attribute vec4 r;\n", "").replace("q + r", "q") } else { VS.to_string() };
        let data = vec![0u8; bytes];
        let mut vbo: [GLuint; 2] = [0; 2];
        // SAFETY: plain GL calls; `data` holds `bytes` bytes.
        unsafe {
            glUseProgram(program(&vs, FS));
            glViewport(0, 0, 64, 64);
            glGenBuffers(2, vbo.as_mut_ptr());
            for b in vbo {
                glBindBuffer(GL_ARRAY_BUFFER, b);
                glBufferData(GL_ARRAY_BUFFER, bytes as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
            }
            for (k, a) in arrays.iter().enumerate() {
                let k = k as GLuint;
                glBindBuffer(GL_ARRAY_BUFFER, vbo[a.buffer]);
                glEnableVertexAttribArray(k);
                glVertexAttribPointer(k, a.size, a.ty, 0, a.stride, a.offset as *const c_void);
                glVertexAttribDivisor(k, a.divisor);
            }
        }
        no_error("the setup");
        let _ = take_kicks();
        // SAFETY: plain GL calls on the bound arrays.
        let e = unsafe {
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 4);
            let e = glGetError();
            glFinish();
            e
        };
        (e, front_end(&take_kicks()))
    })
}

/// [`draw`] out of buffers that hold every vertex.
fn drawn(arrays: &[Array]) -> Fe {
    let (e, fe) = draw(arrays, 4096);
    assert_eq!(e, GL_NO_ERROR, "glDrawArraysInstanced");
    assert_eq!(fe.counts, [4], "ONE DRAW_INSTANCED carrying the 4 instances");
    fe
}

/// Both arrays keep a stream of their own: stream k at array k's own address,
/// its stride and divisor, element k at START 0.
fn check_apart(a: Array, b: Array) {
    let fe = drawn(&[a, b]);
    assert_eq!(fe.streams(), 2, "{fe:x?}");
    for (k, x) in [a, b].iter().enumerate() {
        let bytes = x.size as u32 * if x.ty == GL_FLOAT { 4 } else { 1 };
        assert_eq!(fe.elem(k), (k, 0, bytes, true), "element {k}");
        assert_eq!(fe.control[k], vertex_stream_stride(x.stride as u32), "stream {k}'s stride");
        assert_eq!(fe.divisor[k], x.divisor, "stream {k}'s divisor");
    }
    if a.buffer == b.buffer {
        assert_eq!(fe.base[1].wrapping_sub(fe.base[0]), (b.offset as u32).wrapping_sub(a.offset as u32));
    }
}

/// Both arrays are one stream at the lower one's address, and each element
/// is read where it is read when the two have a stream each (the second
/// array at divisor 1). Returns the two elements.
fn check_merged(a: Array, b: Array) -> [(usize, u32, u32, bool); 2] {
    let fe = drawn(&[a, b]);
    assert_eq!(fe.streams(), 1, "{fe:x?}");
    assert_eq!(fe.control[0], vertex_stream_stride(a.stride as u32), "the buffer's stride");
    assert_eq!(fe.divisor[0], a.divisor, "the arrays' divisor");
    let apart = drawn(&[a, Array { divisor: a.divisor + 1, ..b }]);
    assert_eq!(apart.streams(), 2, "{apart:x?}");
    for k in 0..2 {
        assert_eq!(fe.address(k), apart.address(k), "element {k} is read from its array's own address");
    }
    assert_eq!(fe.base[0], apart.base[0].min(apart.base[1]), "the base is the lower array's address");
    [fe.elem(0), fe.elem(1)]
}

/// Per-vertex attribute 0 and per-instance attribute 1 (divisor 2), and two
/// per-instance ones of divisors 1 and 2.
#[test]
fn different_divisors_keep_their_own_streams() {
    check_apart(vec4(32, 0), Array { divisor: 2, ..vec4(32, 16) });
    check_apart(Array { divisor: 1, ..vec4(32, 0) }, Array { divisor: 2, ..vec4(32, 16) });
}

/// The former control of two streams: both per vertex are one run of
/// consecutive elements. Two per-instance arrays of one divisor merge too.
#[test]
fn interleaved_arrays_of_one_divisor_are_one_stream() {
    let run = [(0, 0, 16, false), (0, 16, 32, true)];
    assert_eq!(check_merged(vec4(32, 0), vec4(32, 16)), run);
    let inst = |offset| Array { divisor: 2, ..vec4(32, offset) };
    assert_eq!(check_merged(inst(0), inst(16)), run);
}

/// Neither array at the buffer's start, a gap between them, and the lower one
/// first or last.
#[test]
fn the_base_is_the_lowest_offset() {
    assert_eq!(check_merged(vec4(64, 8), vec4(64, 40)), [(0, 0, 16, true), (0, 32, 16, true)]);
    assert_eq!(check_merged(vec4(64, 40), vec4(64, 8)), [(0, 32, 16, true), (0, 0, 16, true)]);
}

/// START + size up to 255 fits; past it the arrays stay apart, in either order.
#[test]
fn an_offset_past_the_element_field_is_not_merged() {
    assert_eq!(check_merged(vec4(252, 4), vec4(252, 240)), [(0, 0, 16, true), (0, 236, 16, true)]);
    check_apart(vec4(252, 4), vec4(252, 244));
    check_apart(vec4(252, 244), vec4(252, 4));
}

#[test]
fn arrays_that_are_not_interleaved_are_not_merged() {
    check_apart(vec4(32, 0), vec4(48, 16)); /* strides */
    check_apart(vec4(32, 0), Array { buffer: 1, ..vec4(32, 16) }); /* buffers */
    check_apart(vec4(32, 0), vec4(32, 32)); /* a whole stride apart */
    check_apart(vec4(32, 0), Array { ty: GL_UNSIGNED_BYTE, ..vec4(32, 18) }); /* not whole dwords */
}

/// A third array of another buffer between two that merge: the run ends at it.
#[test]
fn a_third_buffer_does_not_split_the_stream() {
    let fe = drawn(&[vec4(32, 0), Array { buffer: 1, ..vec4(16, 0) }, vec4(32, 16)]);
    assert_eq!(fe.streams(), 2, "{fe:x?}");
    assert_eq!([fe.elem(0), fe.elem(1), fe.elem(2)], [(0, 0, 16, true), (1, 0, 16, true), (0, 16, 16, true)]);
    assert_eq!(fe.control[..2], [vertex_stream_stride(32), vertex_stream_stride(16)]);
}

/// Three vertices of 32 bytes, the last cut behind its second element (8
/// bytes at 16): 88 bytes hold all that is read, 87 do not, merged or not.
#[test]
fn a_cut_last_vertex_is_drawn_and_a_cut_element_refused() {
    for divisor in [0, 1] {
        /* at divisor 1 the second array has four elements, one an instance */
        let whole = if divisor == 0 { 2 * 32 + 24 } else { 3 * 32 + 24 };
        let arrays = [vec4(32, 0), Array { size: 2, divisor, ..vec4(32, 16) }];
        let (e, fe) = draw(&arrays, whole);
        assert_eq!((e, fe.streams()), (GL_NO_ERROR, 1 + divisor as usize), "{whole} bytes");
        assert_eq!(fe.counts, [4]);
        let (e, fe) = draw(&arrays, whole - 1);
        assert_eq!(e, GL_INVALID_OPERATION, "{} bytes", whole - 1);
        assert!(fe.counts.is_empty(), "a refused draw reaches no kick");
    }
}
