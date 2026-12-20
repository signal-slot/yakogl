// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (X2 / i.MX8MP): a glVertexAttribPointer array in a buffer object
//! that is narrower than its shader input -- a vector map's packed colour,
//! two floats feeding a `vec4` -- is fetched where it lies, and an indexed
//! draw of it reads no index on the CPU.
//!
//! Mapbox's fill program on the X2 (program "80" of the peer's Mapbox
//! Streets trace): `a_pos` an `ivec2` from a GL_SHORT size 2 integer array,
//! `a_color` a `vec4` from a GL_FLOAT size 2 array, `a_opacity` a `vec2`
//! from a GL_FLOAT size 2 array, glDrawElements of 894..4122 u16 indices
//! from an element buffer. Every such draw took 0.8..1.1 us per index on the
//! CPU and never waited for the GPU: the GL core converted `a_color` to four
//! floats per vertex, which needs the vertex range, so it read every index
//! of the element buffer and every vertex of the array from their
//! non-cacheable mapping (src/osal/zephyr_gc.c).
//!
//! GL fills the components such an array lacks with (0, 0, 0, 1) (ES 3.0
//! 2.8). The GC7000's vertex element names the array's own component count
//! (CONFIG0 NUM) and the front end fills the rest of the input register:
//! Mesa 26.2.1's etnaviv programs NUM from the source format alone
//! (etnaviv_state.c:766) and keys no shader on the vertex formats
//! (etnaviv_shader.h, `struct etna_shader_key`), so its GL draws rely on
//! that fill. The back end says so with `GLES_ATTRIBF_NARROW`, and the GL
//! core hands it the narrow array in place with the array's components.
//!
//! The test reads the vertex-element words and stream bases one draw
//! programmed, fetches every vertex the way those words name (NUM
//! components of the source type, the rest of the input (0, 0, 0, 1)) and
//! compares the values with GL's. It also checks the index stream is the
//! element buffer itself and that the CPU invalidated none of it (no read).
//! An integer array (glVertexAttribIPointer) narrower than its input is
//! still widened by the GL core, because its `w` is the integer 1.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_int_byte_short_attrib.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_narrow_attrib_in_place
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawElements;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer};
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
    /// Every cache_invd: the CPU about to read GPU memory (address, bytes).
    invd: Vec<(usize, usize)>,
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

unsafe extern "C" fn p_invd(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.invd.push((cpu as usize, n)));
}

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
    cache_invd: Some(p_invd),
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

/// A linked program of `vs` and `fs`, attribute `p` at 0, `q` at 1 and `r` at 2
/// (Mapbox's fill program names them a_pos, a_color and a_opacity).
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

/// The bytes at GPU address `gpu`, `len` long, out of the stand-in's memory.
fn gpu_bytes(gpu: u64, len: usize) -> Vec<u8> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation below the address");
        let at = (gpu - base) as usize;
        // SAFETY: the allocation's words, viewed as bytes.
        let bytes = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.mem.len() * 8) };
        assert!(at + len <= bytes.len(), "0x{gpu:x}+{len} runs past its allocation");
        bytes[at..at + len].to_vec()
    })
}

/* ---- the cases --------------------------------------------------------------------- */

/// Mapbox's fill program, reduced: the three inputs and their types.
const VS: &str = "#version 300 es\nin highp ivec2 p;\nin highp vec4 q;\nin highp vec2 r;\n\
                  out highp vec4 v;\n\
                  void main() { v = q * r.x + vec4(r.y); gl_Position = vec4(vec2(p), 0.0, 1.0); }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nin highp vec4 v;\nout vec4 o;\n\
                  void main() { o = v; }\n";

/// What one draw programmed for elements 0..3: CONFIG0, SCALE, and the
/// stream's base address and control word; and the index stream's base.
#[derive(Clone, Copy, Debug)]
struct Elem {
    cfg0: u32,
    scale: u32,
    base: u32,
    control: u32,
}

/// The vertex-element and stream words in force at each DRAW_INSTANCED, and
/// the index stream's base address.
fn draws(kicks: &[Vec<u32>]) -> Vec<([Elem; 3], u32)> {
    let none = Elem { cfg0: u32::MAX, scale: u32::MAX, base: u32::MAX, control: u32::MAX };
    let mut cur = [none; 3];
    let mut index_base = u32::MAX;
    let mut out = Vec::new();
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
                        if r == GC_FE_INDEX_STREAM_BASE_ADDR {
                            index_base = v;
                        }
                        for (s, e) in cur.iter_mut().enumerate() {
                            let s = s as u32;
                            if r == nfe_generic_attrib_config0(s) {
                                e.cfg0 = v;
                            } else if r == nfe_generic_attrib_scale(s) {
                                e.scale = v;
                            } else if r == nfe_vertex_streams_base_addr(s) {
                                e.base = v;
                            } else if r == nfe_vertex_streams_control(s) {
                                e.control = v;
                            }
                        }
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    out.push((cur, index_base));
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    out
}

/// The CONFIG0 NUM field as a count: 0 encodes four.
fn num(cfg0: u32) -> usize {
    match (cfg0 >> 12) & 0x3 {
        0 => 4,
        n => n as usize,
    }
}

/// The four floats a float-converting element puts in its input register,
/// fetched from `src` per its CONFIG0 (TYPE, NUM, NORMALIZE): NUM
/// components of the source type, then GL's (0, 0, 0, 1) for the rest,
/// which the front end supplies. `None` for a type this model lacks.
fn fetch_float(cfg0: u32, src: &[u8]) -> Option<[f32; 4]> {
    let norm = cfg0 & (0x3 << 14) == attrib_normalize(GC_NORMALIZE_SIGN_EXTEND);
    let mut v = [0.0, 0.0, 0.0, 1.0];
    for (c, out) in v.iter_mut().enumerate().take(num(cfg0)) {
        *out = match cfg0 & 0xf {
            GC_DATA_TYPE_FLOAT => f32::from_le_bytes(src[c * 4..c * 4 + 4].try_into().unwrap()),
            GC_DATA_TYPE_SHORT => {
                let x = i16::from_le_bytes([src[c * 2], src[c * 2 + 1]]);
                if norm {
                    (f32::from(x) / 32767.0).max(-1.0)
                } else {
                    f32::from(x)
                }
            }
            _ => return None,
        };
    }
    Some(v)
}

/// A buffer object on `target` holding `bytes`.
unsafe fn buffer(target: GLenum, bytes: &[u8]) -> GLuint {
    let mut b: GLuint = 0;
    // SAFETY: plain GL calls; `bytes` outlives glBufferData.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    b
}

fn le<T: Copy, const N: usize>(v: &[T], to: impl Fn(T) -> [u8; N]) -> Vec<u8> {
    v.iter().flat_map(|&x| to(x)).collect()
}

const VERTS: usize = 4;
/// a_pos: GL_SHORT x2, stride 4.
const POS: [i16; 2 * VERTS] = [-1, -1, 1, -1, -1, 1, 1, 1];
/// a_color: GL_FLOAT x2 (a packed colour pair), stride 8.
const COLOR: [f32; 2 * VERTS] = [0.25, 0.5, 1.0, 2.0, -3.0, 4.5, 8.0, -16.0];
/// a_opacity: GL_FLOAT x2, stride 8.
const OPACITY: [f32; 2 * VERTS] = [1.0, 0.0, 0.5, 0.25, 0.75, 1.0, 0.125, 2.0];
/// Two triangles over the four vertices.
const INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// The words and fetched bytes of one fill draw.
struct Drawn {
    elems: [Elem; 3],
    index_base: u32,
    /// The GPU addresses of the three vertex buffers and the element buffer.
    vbo: [u64; 3],
    ibo: u64,
    /// The bytes of the a_color stream, VERTS elements (or converted rows)
    /// from its base.
    color_span: Vec<u8>,
    /// Whether the CPU invalidated (to read) any byte of the element buffer.
    indices_read: bool,
}

/// Mapbox's fill draw: `color` binds a_color (GL_FLOAT x2 unless the case
/// changes it), the others as the trace.
fn fill_draw(color: impl FnOnce()) -> Drawn {
    let mut d = None;
    with_backend(|| {
        let vbo;
        let ibo;
        // SAFETY: plain GL calls; the data are statics.
        unsafe {
            glUseProgram(program(VS, FS));
            glViewport(0, 0, 64, 64);
            let a = buffer(GL_ARRAY_BUFFER, &le(&POS, i16::to_le_bytes));
            glVertexAttribIPointer(0, 2, GL_SHORT, 4, core::ptr::null());
            let b = buffer(GL_ARRAY_BUFFER, &le(&COLOR, f32::to_le_bytes));
            color();
            let c = buffer(GL_ARRAY_BUFFER, &le(&OPACITY, f32::to_le_bytes));
            glVertexAttribPointer(2, 2, GL_FLOAT, 0, 8, core::ptr::null());
            for i in 0..3 {
                glEnableVertexAttribArray(i);
            }
            let e = buffer(GL_ELEMENT_ARRAY_BUFFER, &le(&INDICES, u16::to_le_bytes));
            let group = yakogl::gl::context::current().expect("a current context").group;
            let addr = |n: GLuint| yakogl::gl::buffer_table::live(group, n).expect("a live buffer").mem;
            vbo = [addr(a).gpu, addr(b).gpu, addr(c).gpu];
            let em = addr(e);
            ibo = (em.gpu, em.cpu as usize, em.size);
        }
        no_error("the setup");
        let _ = take_kicks();
        with_platform(|p| p.invd.clear());
        let refused = yakogl::vivante::backend::gc_refused_draws();
        // SAFETY: plain GL calls on the bound arrays and element buffer.
        unsafe {
            glDrawElements(GL_TRIANGLES, INDICES.len() as GLsizei, GL_UNSIGNED_SHORT, core::ptr::null());
        }
        no_error("glDrawElements");
        let invd = with_platform(|p| core::mem::take(&mut p.invd));
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(yakogl::vivante::backend::gc_refused_draws().wrapping_sub(refused), 0, "nothing refused");
        let words = draws(&take_kicks());
        assert_eq!(words.len(), 1, "one hardware draw");
        let (elems, index_base) = words[0];
        let (igpu, icpu, isize) = ibo;
        let indices_read = invd.iter().any(|&(at, n)| at < icpu + isize && icpu < at + n);
        /* in place: the array's 8-byte elements; converted: 16-byte rows */
        let row = if u64::from(elems[1].base) == vbo[1] { 8 } else { 16 };
        let color_span = gpu_bytes(u64::from(elems[1].base), row * VERTS);
        d = Some(Drawn { elems, index_base, vbo, ibo: igpu, color_span, indices_read });
    });
    d.unwrap()
}

/// The fill draw of the trace: a_color is fetched in place with NUM 2, the
/// fetch reads (x, y, 0, 1) for every vertex, and the indices are read by
/// the GPU from the element buffer, never by the CPU.
#[test]
fn a_packed_colour_narrower_than_its_vec4_is_fetched_in_place() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: a plain GL call on the bound buffer.
    let d = fill_draw(|| unsafe { glVertexAttribPointer(1, 2, GL_FLOAT, 0, 8, core::ptr::null()) });
    let e = d.elems[1];
    assert_eq!(u64::from(e.base), d.vbo[1], "a_color is read from its buffer, not a converted copy");
    assert_eq!(e.cfg0 & 0xf, GC_DATA_TYPE_FLOAT, "a_color: float");
    assert_eq!(num(e.cfg0), 2, "a_color: the array's two components; the fetch fills z and w");
    assert_eq!(vertex_stream_stride(e.control), 8, "a_color: the array's own stride");
    assert_eq!(e.scale, 1.0f32.to_bits());
    for v in 0..VERTS {
        let got = fetch_float(e.cfg0, &d.color_span[v * 8..]).unwrap();
        assert_eq!(got, [COLOR[2 * v], COLOR[2 * v + 1], 0.0, 1.0], "a_color vertex {v}: GL's (x, y, 0, 1)");
    }
    /* the full-width arrays, fetched in place as before */
    assert_eq!(u64::from(d.elems[0].base), d.vbo[0], "a_pos in place");
    assert_eq!(num(d.elems[0].cfg0), 2, "a_pos: ivec2");
    assert_eq!(u64::from(d.elems[2].base), d.vbo[2], "a_opacity in place");
    assert_eq!(num(d.elems[2].cfg0), 2, "a_opacity: vec2");
    assert_eq!(u64::from(d.index_base), d.ibo, "the GPU reads the indices from the element buffer");
    assert!(!d.indices_read, "the CPU reads none of the indices");
}

/// A normalised GL_SHORT x3 array into the vec4: in place with NUM 3, and
/// the fetch reads (x/32767, y/32767, z/32767, 1).
#[test]
fn a_normalised_short_array_narrower_than_its_input_is_fetched_in_place() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: a plain GL call on the bound buffer (COLOR's 32 bytes hold
    // four 6-byte elements at stride 8).
    let d = fill_draw(|| unsafe { glVertexAttribPointer(1, 3, GL_SHORT, 1, 8, core::ptr::null()) });
    let e = d.elems[1];
    assert_eq!(u64::from(e.base), d.vbo[1], "in place");
    assert_eq!(e.cfg0 & 0xf, GC_DATA_TYPE_SHORT, "short");
    assert_eq!(e.cfg0 & (0x3 << 14), attrib_normalize(GC_NORMALIZE_SIGN_EXTEND), "normalised");
    assert_eq!(num(e.cfg0), 3);
    let src = le(&COLOR, f32::to_le_bytes);
    for v in 0..VERTS {
        let s = |c: usize| i16::from_le_bytes([src[v * 8 + 2 * c], src[v * 8 + 2 * c + 1]]);
        let n = |x: i16| (f32::from(x) / 32767.0).max(-1.0);
        let got = fetch_float(e.cfg0, &d.color_span[v * 8..]).unwrap();
        assert_eq!(got, [n(s(0)), n(s(1)), n(s(2)), 1.0], "vertex {v}");
    }
    assert!(!d.indices_read, "the CPU reads none of the indices");
}

/// An integer array narrower than its input is still widened by the GL core
/// (its `w` is the integer 1, which the back end does not claim to fill):
/// four components from a converted copy, the integer 1 in `w`, and the
/// indices read for the vertex range. The input is a vec4 here, which GL
/// leaves undefined for an integer array; only the GL core's path is
/// pinned, not what the shader would read.
#[test]
fn an_integer_array_narrower_than_its_input_is_still_widened() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: a plain GL call on the bound buffer.
    let d = fill_draw(|| unsafe { glVertexAttribIPointer(1, 2, GL_INT, 8, core::ptr::null()) });
    let e = d.elems[1];
    assert_ne!(u64::from(e.base), d.vbo[1], "converted, not in place");
    assert_eq!(num(e.cfg0), 4, "four components");
    let w = u32::from_le_bytes(d.color_span[12..16].try_into().unwrap());
    assert_eq!(w, 1, "w is the integer 1");
    assert!(d.indices_read, "the vertex range needs the indices");
}
