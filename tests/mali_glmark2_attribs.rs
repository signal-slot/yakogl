// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of the Mali back end (plan #367): attribute binding and
//! the vertex layouts glmark2-es2 feeds. glmark2 asks for its attributes by
//! name (`position`, `normal`, `texcoord`, `tangent`) with glGetAttribLocation
//! after link, binds them with glBindAttribLocation before link in some
//! scenes, and feeds them from one VBO with a stride and offsets or from one
//! VBO per attribute. The shaders are written for this test.
//!
//! Checked: glGetAttribLocation and glGetActiveAttrib after link (names,
//! types, sizes, -1 for an unknown name); glBindAttribLocation before link is
//! what glGetAttribLocation reports and which array feeds which shader input;
//! an interleaved position/normal/texcoord/tangent VBO with a header (so every
//! offset is non-zero) and separate VBOs fetch the right floats for every
//! vertex; a disabled array feeds its glVertexAttrib4f constant; an array the
//! shader does not read can stay enabled (also pointing past its data). Every
//! GL call is followed by glGetError() == GL_NO_ERROR, and `mali_draw` must
//! accept every draw.
//!
//! Pixels: the real Mali back end runs over a mock OSAL; no GPU runs, so no
//! pixel is drawn (the host limit of `tests/mali_glmark2_client_arrays.rs`).
//! The colour a vertex gives is fixed by what its inputs fetch (the vertex
//! shader sums them into the varying the fragment shader writes), so the test
//! reads back what the GPU would be handed: each draw's attribute records and
//! the bytes behind them, vertex by vertex, against the colour each vertex
//! must give (`colour_of`). glReadPixels is called after each draw and must
//! raise no error; its values are left to the board session.
//!
//! No tools/check.sh row yet: check-rows-367d's successor adds it.
//!
//! Client-side arrays are `tests/mali_glmark2_client_arrays.rs`'s.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_attribs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{
    glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttrib4f, glVertexAttribPointer,
};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

static FENCES: AtomicI64 = AtomicI64::new(0);

/// Buffers made so far: (GPU VA, CPU address, bytes). Each VA is its number
/// times 16 MiB, far from any CPU address.
static BUFFERS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    let mut b = BUFFERS.lock().unwrap();
    let gpu = 0x40_0000_0000 + (b.len() as u64 + 1) * (16 << 20);
    b.push((gpu, cpu as usize, size));
    *out = OsalGpuMem { cpu, gpu, phys: 0, size, impl_: cpu };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// The CPU address of `n` bytes at GPU VA `gpu`, inside one buffer.
fn cpu_of(gpu: u64, n: usize) -> Option<usize> {
    let b = BUFFERS.lock().unwrap();
    let &(g, cpu, size) = b.iter().find(|&&(g, _, s)| (g..g + s as u64).contains(&gpu))?;
    let off = (gpu - g) as usize;
    (off + n <= size).then_some(cpu + off)
}

unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    let _ = (kick, len);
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

/// The OSAL's log hook: the library only calls it as `log("%s", line)`.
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
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: the same calling convention for these arguments.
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

/* ---- what the back end was given ---------------------------------------- */

/// One attribute record of a draw, with the bytes behind it copied out (the
/// core reuses its staging for the next draw).
#[derive(Clone, Debug)]
struct Attr {
    vi_reg: u8,
    components: u8,
    stride: u32,
    offset: u32,
    staged: bool,
    data: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Seen {
    index_count: u32,
    index_size: u8,
    indices: Vec<u8>,
    attribs: Vec<Attr>,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let dr = &*d;
    let mali = yakogl::mali::backend::mali_draw(d);
    let mut attribs = Vec::new();
    for a in &dr.attribs[..dr.num_attribs as usize] {
        let (staged, data) = if !a.cpu.is_null() {
            (true, core::slice::from_raw_parts(a.cpu.cast::<u8>(), a.cpu_bytes as usize).to_vec())
        } else {
            let n = a.buffer_bytes as usize;
            let cpu = cpu_of(a.buffer_gpu, n).expect("the attribute's buffer");
            (false, core::slice::from_raw_parts(cpu as *const u8, n).to_vec())
        };
        attribs.push(Attr {
            vi_reg: a.vi_reg,
            components: a.components,
            stride: a.stride,
            offset: a.offset,
            staged,
            data,
        });
    }
    let n = dr.index_count as usize * dr.index_size as usize;
    let indices = if dr.index_count == 0 || (dr.index_cpu.is_null() && dr.index_buf_gpu == 0) {
        Vec::new()
    } else if !dr.index_cpu.is_null() {
        core::slice::from_raw_parts(dr.index_cpu.cast::<u8>(), n).to_vec()
    } else {
        let cpu = cpu_of(dr.index_buf_gpu, n).expect("the index buffer");
        core::slice::from_raw_parts(cpu as *const u8, n).to_vec()
    };
    SEEN.lock().unwrap().push(Seen { index_count: dr.index_count, index_size: dr.index_size, indices, attribs, mali });
    mali
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

const N: GLsizei = 32;

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
        // SAFETY: the Mali table copied bit for bit with only `draw`
        // replaced; the OSAL and the copy are leaked; the lock serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            let mut b: YakoglBackend = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
            b.draw = Some(b_draw);
            backend::g_backend = Box::leak(Box::new(b));
            assert_eq!(yakogl::mali::backend::mali_init(), 0);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(N as u32, N as u32).is_null());
            glViewport(0, 0, N, N);
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn ok(what: &str) {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: glGetError 0x{e:x}");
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
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

/* ---- programs ------------------------------------------------------------ */

const VS: &str = "attribute vec3 position;\nattribute vec3 normal;\nattribute vec2 texcoord;\n\
                  attribute vec3 tangent;\nvarying vec4 v_c;\n\
                  void main() { gl_Position = vec4(position, 1.0); \
                  v_c = vec4(normal + tangent + vec3(texcoord, 0.0), 1.0); }\n";
const FS: &str = "precision mediump float;\nvarying vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n";

/// Position and normal only, with `texcoord` declared but not read.
const VS_PN: &str = "attribute vec3 position;\nattribute vec3 normal;\nattribute vec2 texcoord;\n\
                     varying vec4 v_c;\n\
                     void main() { gl_Position = vec4(position, 1.0); v_c = vec4(normal, 1.0); }\n";
const FS_PN: &str = FS;

/// Link `vs` + `fs`, with `binds` (name, index) set before the link.
fn program(vs: &str, fs: &str, binds: &[(&str, GLuint)]) -> GLuint {
    let (vs, fs) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls; NUL-terminated names.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        for &(name, i) in binds {
            let n = CString::new(name).unwrap();
            glBindAttribLocation(p, i, n.as_ptr());
        }
        ok("glBindAttribLocation");
        glLinkProgram(p);
        let mut st: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut st);
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(st, 1, "link: {}", String::from_utf8_lossy(&log[..n as usize]));
        glUseProgram(p);
        ok("glUseProgram");
        p
    }
}

fn location(p: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    // SAFETY: plain GL call.
    let l = unsafe { glGetAttribLocation(p, n.as_ptr()) };
    ok("glGetAttribLocation");
    l
}

/// The four named locations of [`VS`], each in 0..16 and all different.
fn locations(p: GLuint) -> [GLuint; 4] {
    let l = ["position", "normal", "texcoord", "tangent"].map(|n| location(p, n));
    for (i, &a) in l.iter().enumerate() {
        assert!((0..16).contains(&a), "location {i}: {a}");
        assert!(!l[..i].contains(&a), "locations {l:?} repeat");
    }
    l.map(|a| a as GLuint)
}

/// glGetActiveAttrib over every active attribute: (name, size, type).
fn active_attribs(p: GLuint) -> Vec<(String, GLint, GLenum)> {
    let (mut count, mut maxlen) = (0, 0);
    // SAFETY: plain GL calls into live locals.
    unsafe {
        glGetProgramiv(p, GL_ACTIVE_ATTRIBUTES, &mut count);
        glGetProgramiv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH, &mut maxlen);
    }
    ok("glGetProgramiv");
    let mut out = Vec::new();
    for i in 0..count as GLuint {
        let mut name = [0u8; 64];
        let (mut len, mut size, mut ty) = (0, 0, 0);
        // SAFETY: `name` holds 64 bytes.
        unsafe { glGetActiveAttrib(p, i, 64, &mut len, &mut size, &mut ty, name.as_mut_ptr().cast()) };
        ok("glGetActiveAttrib");
        let s = String::from_utf8_lossy(&name[..len as usize]).into_owned();
        assert_eq!(name[len as usize], 0, "{s}: NUL-terminated");
        assert!(len < maxlen, "{s}: GL_ACTIVE_ATTRIBUTE_MAX_LENGTH {maxlen} counts the NUL");
        out.push((s, size, ty));
    }
    out.sort();
    out
}

/* ---- geometry: four vertices, glmark2's attribute set ------------------- */

const POS: [[f32; 3]; 4] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, 1.0, 0.5]];
const NRM: [[f32; 3]; 4] = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.5, 0.5, 0.75]];
const TEX: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
const TAN: [[f32; 3]; 4] = [[0.125, 0.0, 0.0], [0.0, 0.25, 0.0], [0.0, 0.0, 0.375], [0.0625, 0.0625, 0.0625]];
static IDX: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// The interleaved layout: a 16-byte header, then per vertex position (12),
/// normal (12), texcoord (8), tangent (12): 44 bytes, so no offset is zero.
const HEADER: usize = 16;
const STRIDE: usize = 44;
const OFF: [usize; 4] = [HEADER, HEADER + 12, HEADER + 24, HEADER + 32];

fn interleaved() -> Vec<u8> {
    let mut b = vec![0xa5u8; HEADER];
    for v in 0..4 {
        for f in POS[v].iter().chain(&NRM[v]).chain(&TEX[v]).chain(&TAN[v]) {
            b.extend_from_slice(&f.to_le_bytes());
        }
    }
    assert_eq!(b.len(), HEADER + 4 * STRIDE);
    b
}

/// The colour [`VS`] passes and [`FS`] writes at vertex `v`, from its inputs: the value a
/// board's glReadPixels shows at that corner (before UNORM8 rounding).
fn colour_of(n: &[f32], t: &[f32], g: &[f32]) -> [f32; 4] {
    [n[0] + g[0] + t[0], n[1] + g[1] + t[1], n[2] + g[2], 1.0]
}

fn vbo(data: &[u8]) -> GLuint {
    let mut b = 0;
    // SAFETY: plain GL calls from a live slice.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, data.len() as isize, data.as_ptr().cast(), GL_STATIC_DRAW);
    }
    ok("glBufferData");
    b
}

fn floats(v: &[&[f32]]) -> Vec<u8> {
    v.iter().flat_map(|a| a.iter()).flat_map(|f| f.to_le_bytes()).collect()
}

fn ibo() -> GLuint {
    let mut b = 0;
    // SAFETY: IDX is static.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, 12, IDX.as_ptr().cast(), GL_STATIC_DRAW);
    }
    ok("index buffer");
    b
}

/// Point attribute `index` at `components` floats of buffer `b`.
fn pointer(index: GLuint, b: GLuint, components: GLint, stride: usize, offset: usize) {
    // SAFETY: a byte offset into a bound buffer.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glVertexAttribPointer(index, components, GL_FLOAT, 0, stride as GLsizei, offset as *const c_void);
        glEnableVertexAttribArray(index);
    }
    ok("glVertexAttribPointer");
}

/// glDrawElements over the index buffer, then glReadPixels: the draw the
/// back end was handed.
fn draw(what: &str) -> Seen {
    SEEN.lock().unwrap().clear();
    // SAFETY: an index buffer is bound; `px` holds one RGBA8 pixel.
    unsafe {
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
        ok(&format!("{what}: glDrawElements"));
        glFinish();
        ok(&format!("{what}: glFinish"));
        let mut px = [0u8; 4];
        glReadPixels(N / 2, N / 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        ok(&format!("{what}: glReadPixels"));
    }
    let s = SEEN.lock().unwrap().pop().expect("the draw reached the back end");
    assert_eq!(s.mali, 0, "{what}: mali_draw refused");
    assert_eq!((s.index_count, s.index_size), (6, 2), "{what}");
    let got: Vec<u16> = s.indices.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(got, IDX, "{what}: the index words");
    s
}

/// The floats attribute `a` fetches for vertex `v`.
fn fetch(a: &Attr, v: usize) -> Vec<f32> {
    let at = a.offset as usize + v * a.stride as usize;
    (0..a.components as usize)
        .map(|c| {
            let b = &a.data[at + 4 * c..at + 4 * c + 4];
            f32::from_le_bytes([b[0], b[1], b[2], b[3]])
        })
        .collect()
}

/// The record that fetches `table[v]` at every vertex `v`, the one shader
/// input fed from it.
fn record<'a, const C: usize>(s: &'a Seen, table: &[[f32; C]; 4], what: &str) -> &'a Attr {
    let hits: Vec<&Attr> =
        s.attribs.iter().filter(|a| a.components as usize == C && (0..4).all(|v| fetch(a, v) == table[v])).collect();
    assert_eq!(hits.len(), 1, "{what}: one record fetches {table:?}; the draw has {:#?}", s.attribs);
    hits[0]
}

/// The draw of [`VS`] fetches POS, NRM, TEX and TAN, each into its own
/// register, and each vertex's inputs give its colour.
fn check_four(s: &Seen, what: &str) -> [u8; 4] {
    assert_eq!(s.attribs.len(), 4, "{what}: attributes {:#?}", s.attribs);
    let p = record(s, &POS, &format!("{what}: position"));
    let n = record(s, &NRM, &format!("{what}: normal"));
    let t = record(s, &TEX, &format!("{what}: texcoord"));
    let g = record(s, &TAN, &format!("{what}: tangent"));
    let regs = [p.vi_reg, n.vi_reg, t.vi_reg, g.vi_reg];
    for i in 0..4 {
        assert!(!regs[..i].contains(&regs[i]), "{what}: registers {regs:?} repeat");
    }
    for v in 0..4 {
        let want = colour_of(&NRM[v], &TEX[v], &TAN[v]);
        assert_eq!(colour_of(&fetch(n, v), &fetch(t, v), &fetch(g, v)), want, "{what}: vertex {v} colour");
    }
    regs
}

fn delete(bufs: &[GLuint], p: GLuint) {
    // SAFETY: names made by the test.
    unsafe {
        for i in 0..16 {
            glDisableVertexAttribArray(i);
        }
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glDeleteBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        glUseProgram(0);
        glDeleteProgram(p);
    }
    ok("delete");
}

/* ---- the cases ------------------------------------------------------------ */

/// After link: glGetAttribLocation gives four different locations and -1 for
/// a name the shader lacks; glGetActiveAttrib lists the four with their types.
#[test]
fn locations_and_active_attribs_after_link() {
    let _g = context();
    let p = program(VS, FS, &[]);
    locations(p);
    assert_eq!(location(p, "colour"), -1, "an unknown name");
    assert_eq!(location(p, "gl_Vertex"), -1, "a gl_ name");
    let want: Vec<(String, GLint, GLenum)> = vec![
        ("normal".into(), 1, GL_FLOAT_VEC3),
        ("position".into(), 1, GL_FLOAT_VEC3),
        ("tangent".into(), 1, GL_FLOAT_VEC3),
        ("texcoord".into(), 1, GL_FLOAT_VEC2),
    ];
    assert_eq!(active_attribs(p), want);
    delete(&[], p);
}

/// glBindAttribLocation before link, in an order unlike the declarations
/// (texcoord at 0, position at 3, tangent at 7): glGetAttribLocation reports
/// the bound indices, and the arrays at those indices feed the inputs of
/// those names.
#[test]
fn bind_attrib_location_before_link_is_honoured() {
    let _g = context();
    let binds = [("texcoord", 0), ("normal", 5), ("position", 3), ("tangent", 7)];
    let p = program(VS, FS, &binds);
    for (name, i) in binds {
        assert_eq!(location(p, name), i as GLint, "{name}");
    }
    let b = vbo(&interleaved());
    let e = ibo();
    pointer(3, b, 3, STRIDE, OFF[0]);
    pointer(5, b, 3, STRIDE, OFF[1]);
    pointer(0, b, 2, STRIDE, OFF[2]);
    pointer(7, b, 3, STRIDE, OFF[3]);
    let s = draw("bound locations");
    check_four(&s, "bound locations");

    // A bind made after the link takes effect only at the next link.
    let n = CString::new("position").unwrap();
    // SAFETY: plain GL calls.
    unsafe { glBindAttribLocation(p, 9, n.as_ptr()) };
    ok("glBindAttribLocation after link");
    assert_eq!(location(p, "position"), 3, "before the relink");
    // SAFETY: plain GL calls.
    unsafe { glLinkProgram(p) };
    ok("relink");
    assert_eq!(location(p, "position"), 9, "after the relink");
    delete(&[b, e], p);
}

/// glmark2's default: one VBO, position/normal/texcoord/tangent interleaved
/// with a 44-byte stride after a 16-byte header, the locations asked by name.
#[test]
fn interleaved_vbo_with_offsets() {
    let _g = context();
    let p = program(VS, FS, &[]);
    let l = locations(p);
    let b = vbo(&interleaved());
    let e = ibo();
    for (k, &c) in [3, 3, 2, 3].iter().enumerate() {
        pointer(l[k], b, c, STRIDE, OFF[k]);
    }
    let s = draw("interleaved");
    assert!(s.attribs.iter().all(|a| !a.staged), "a VBO is fetched in place: {:#?}", s.attribs);
    assert!(s.attribs.iter().all(|a| a.stride == STRIDE as u32), "{:#?}", s.attribs);
    check_four(&s, "interleaved");
    delete(&[b, e], p);
}

/// One VBO per attribute (glmark2's `interleave=false`), tightly packed
/// (stride 0) and, for the normal, an explicit stride with a leading pad.
#[test]
fn separate_vbos() {
    let _g = context();
    let p = program(VS, FS, &[]);
    let l = locations(p);
    let bp = vbo(&floats(&POS.iter().map(|v| &v[..]).collect::<Vec<_>>()));
    let mut padded = Vec::new();
    for v in &NRM {
        padded.extend_from_slice(&[0.0f32; 1]);
        padded.extend_from_slice(v);
    }
    let bn = vbo(&floats(&[&padded]));
    let bt = vbo(&floats(&TEX.iter().map(|v| &v[..]).collect::<Vec<_>>()));
    let bg = vbo(&floats(&TAN.iter().map(|v| &v[..]).collect::<Vec<_>>()));
    let e = ibo();
    pointer(l[0], bp, 3, 0, 0);
    pointer(l[1], bn, 3, 16, 4);
    pointer(l[2], bt, 2, 0, 0);
    pointer(l[3], bg, 3, 12, 0);
    let s = draw("separate VBOs");
    assert!(s.attribs.iter().all(|a| !a.staged), "{:#?}", s.attribs);
    check_four(&s, "separate VBOs");
    delete(&[bp, bn, bt, bg, e], p);
}

/// The normal's array disabled: every vertex reads its glVertexAttrib4f
/// value (the shader's vec3 takes x, y, z), and re-enabling it brings the
/// array back.
#[test]
fn disabled_array_takes_its_constant() {
    let _g = context();
    let p = program(VS, FS, &[]);
    let l = locations(p);
    let b = vbo(&interleaved());
    let e = ibo();
    for (k, &c) in [3, 3, 2, 3].iter().enumerate() {
        pointer(l[k], b, c, STRIDE, OFF[k]);
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDisableVertexAttribArray(l[1]);
        glVertexAttrib4f(l[1], 0.25, 0.5, 0.75, 1.0);
    }
    ok("glVertexAttrib4f");
    let s = draw("constant normal");
    assert_eq!(s.attribs.len(), 4, "{:#?}", s.attribs);
    let k = [[0.25f32, 0.5, 0.75]; 4];
    let n = record(&s, &k, "the constant normal");
    assert_eq!(n.stride, 0, "a constant is a zero-stride fetch");
    assert!(n.staged, "a constant is staged");
    let t = record(&s, &TEX, "texcoord");
    let g = record(&s, &TAN, "tangent");
    record(&s, &POS, "position");
    for v in 0..4 {
        let want = colour_of(&k[v], &TEX[v], &TAN[v]);
        assert_eq!(colour_of(&fetch(n, v), &fetch(t, v), &fetch(g, v)), want, "vertex {v} colour");
    }
    // A new constant reaches the next draw.
    // SAFETY: plain GL call.
    unsafe { glVertexAttrib4f(l[1], 1.0, 0.0, 0.5, 1.0) };
    let s = draw("second constant");
    record(&s, &[[1.0f32, 0.0, 0.5]; 4], "the second constant");
    // Enabled again: the array, not the constant.
    // SAFETY: plain GL call.
    unsafe { glEnableVertexAttribArray(l[1]) };
    let s = draw("re-enabled normal");
    check_four(&s, "re-enabled normal");
    delete(&[b, e], p);
}

/// [`VS_PN`] reads position and normal; `texcoord` is declared but unused
/// (so not active, location -1) and arrays 0..8 are all enabled, the extra
/// ones on the same VBO, one of them past the buffer's end: the draw feeds
/// the two inputs only and raises no error.
#[test]
fn unused_attribute_left_enabled() {
    let _g = context();
    let p = program(VS_PN, FS_PN, &[("position", 0), ("normal", 1)]);
    assert_eq!(location(p, "position"), 0);
    assert_eq!(location(p, "normal"), 1);
    assert_eq!(location(p, "texcoord"), -1, "an unused attribute is not active");
    let act = active_attribs(p);
    assert_eq!(act.len(), 2, "{act:?}");
    let b = vbo(&interleaved());
    let e = ibo();
    pointer(0, b, 3, STRIDE, OFF[0]);
    pointer(1, b, 3, STRIDE, OFF[1]);
    for i in 2..8 {
        pointer(i, b, 2, STRIDE, OFF[2]);
    }
    // Far past the end: never fetched, so never checked.
    pointer(6, b, 4, STRIDE, 1 << 20);
    let s = draw("unused arrays enabled");
    assert_eq!(s.attribs.len(), 2, "{:#?}", s.attribs);
    let n = record(&s, &POS, "position").vi_reg;
    assert_ne!(record(&s, &NRM, "normal").vi_reg, n);
    delete(&[b, e], p);
    assert_eq!(backend::draws_refused(), 0);
}
