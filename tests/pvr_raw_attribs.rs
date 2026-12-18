// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex arrays the PowerVR reads in place as raw words, and the vertex
//! shader decodes (issue #29188): through the public GL API on the host,
//! with a PowerVR-shaped back end that claims `GLES_ATTRIBF_RAW` and the
//! online compiler.
//!
//! The oracle is the GL core's CPU conversion, which every such array took
//! before: each draw runs twice, once on a back end that claims the raw
//! words and once on one that does not (the old path), and the values the
//! draw's vertex shader decodes from the raw words (run in the IR evaluator,
//! `shaderc::online::vtxfmt::eval_decoded`, under the key the variant was
//! compiled for) must be the rows the CPU converted: bit for bit, but a
//! normalized integer, which may differ by one unit in the last place
//! (multiplied by the reciprocal there, divided here).
//!
//! The host's GPU memory is rounded up to a page as the Zephyr OSAL rounds
//! it, so the last element's dwords have room past the data store; one test
//! takes the rounding away.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_raw_attribs
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test pvr_raw_attribs
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{gles_attribf_bit, GlesDraw, GlesHeap, YakoglBackend, GLES_ATTRIBF_RAW};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vtxfmt::eval_decoded;
use yakogl::shaderc::{VtxFormat, VtxKey};

/* ---- a context on the host ------------------------------------------------ */

/// Round each GPU allocation up to a page, as the Zephyr OSAL does.
static ROUND_TO_PAGE: AtomicBool = AtomicBool::new(true);

/// GPU allocations made and not freed.
static LIVE_GPU: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    LIVE_GPU.fetch_add(1, Ordering::Relaxed);
    let size = if ROUND_TO_PAGE.load(Ordering::Relaxed) { size.next_multiple_of(4096) } else { size };
    /* a marker after the data, so a lane decoded from it shows */
    let mem = Box::leak(vec![0xA5u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    /* the memory is kept (leaked): the tests read deleted buffers' bytes */
    if !(*mem).impl_.is_null() {
        LIVE_GPU.fetch_sub(1, Ordering::Relaxed);
    }
    *mem = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed for one attribute of a draw.
#[derive(Clone, Debug)]
struct Fetch {
    components: u8,
    /// `GlesAttribFormat`: 0 float32, `GLES_ATTRIBF_RAW` raw words.
    format: u8,
    stride: u32,
    per_instance: u8,
    /// Staged by the GL core: the rows, as dwords. Empty when in place.
    rows: Vec<u32>,
    /// In place: the GPU address of vertex 0's element, and the words the
    /// fetch moves for vertices 0..[`ELEMENTS`] (`components` dwords each,
    /// the registers after them the marker 0xA5A5A5A5).
    at: u64,
    words: Vec<[u32; 4]>,
}

/// What the back end was handed for one draw.
#[derive(Clone, Debug)]
struct Drawn {
    vs: usize,
    /// The vertex shader's code.
    code: Vec<u32>,
    vtx_key: VtxKey,
    /// Staged index bytes (read on the CPU), or none.
    index_cpu: bool,
    index_buf_gpu: u64,
    attribs: Vec<Fetch>,
}

/// Vertices whose in-place words a draw records.
static ELEMENTS: AtomicUsize = AtomicUsize::new(0);
static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let mut attribs = Vec::new();
    for a in &d.attribs[..(d.num_attribs as usize).min(d.attribs.len())] {
        let mut f = Fetch {
            components: a.components,
            format: a.format,
            stride: a.stride,
            per_instance: a.per_instance,
            rows: Vec::new(),
            at: 0,
            words: Vec::new(),
        };
        if a.cpu_bytes != 0 && !a.cpu.is_null() {
            let mut w = vec![0u32; a.cpu_bytes as usize / 4];
            // SAFETY: the contract says `cpu` holds `cpu_bytes` bytes for the
            // duration of the call.
            core::ptr::copy_nonoverlapping(a.cpu as *const u8, w.as_mut_ptr() as *mut u8, a.cpu_bytes as usize);
            f.rows = w;
        } else if a.buffer_gpu != 0 {
            f.at = a.buffer_gpu + u64::from(a.offset);
            for v in 0..ELEMENTS.load(Ordering::Relaxed) {
                let mut w = [0xA5A5_A5A5u32; 4];
                // SAFETY: host test: the GPU address is the buffer's CPU
                // address; the elements the test asks for lie in the
                // allocation, dwords included (what the GL core checked).
                core::ptr::copy_nonoverlapping(
                    (f.at as usize + v * a.stride as usize) as *const u8,
                    w.as_mut_ptr() as *mut u8,
                    a.components as usize * 4,
                );
                f.words.push(w);
            }
        }
        attribs.push(f);
    }
    DRAWS.lock().unwrap().push(Drawn {
        vs: d.vs as usize,
        // SAFETY: as below.
        code: (*d.vs).usc_words().to_vec(),
        // SAFETY: the draw's vertex shader, valid for the call.
        vtx_key: yakogl::shaderc::online::backend::vtx_key_of(&*d.vs),
        index_cpu: !d.index_cpu.is_null(),
        index_buf_gpu: d.index_buf_gpu,
        attribs,
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A PowerVR-shaped back end: float32 as it lies, and raw words
/// (`yakogl_backend_pvr`'s claim; tests/pvr_vertex_attrib_formats.rs pins
/// that table). `native_attrib_formats` is the only field the two differ in.
static RAW: YakoglBackend = YakoglBackend { native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_RAW), ..BACKEND };

/// The same back end without the raw words: every such array is converted
/// on the CPU, the path before issue #29188 and the oracle here.
static CONVERT: YakoglBackend = BACKEND;

const BACKEND: YakoglBackend = YakoglBackend {
    name: c"pvr-raw-attribs".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// Calls of the shader back end's `vertex_variant`: the online back end's,
/// counted.
static VARIANT_CALLS: AtomicUsize = AtomicUsize::new(0);

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn counted_vertex_variant(
    sh: *const yakogl::shaderc::ShcShader,
    key: u64,
    compare_func: u64,
    vtx_lo: u64,
    vtx_hi: u64,
    out: *mut yakogl::shaderc::ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    VARIANT_CALLS.fetch_add(1, Ordering::Relaxed);
    let f = yakogl::shaderc::online::SHC_ONLINE.vertex_variant.expect("the online back end has the entry");
    f(sh, key, compare_func, vtx_lo, vtx_hi, out, log, log_sz)
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: all tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &RAW;
            let counted = yakogl::shaderc::ShcBackend {
                vertex_variant: Some(counted_vertex_variant),
                ..yakogl::shaderc::online::SHC_ONLINE
            };
            yakogl::shaderc::g_shaderc = Box::leak(Box::new(counted));
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    ROUND_TO_PAGE.store(true, Ordering::Relaxed);
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glUseProgram(0);
        for i in 0..8 {
            glDisableVertexAttribArray(i);
            if !yakogl::REPORT_ES2 {
                glVertexAttribDivisor(i, 0);
            }
        }
        while glGetError() != GL_NO_ERROR {}
    }
    DRAWS.lock().unwrap().clear();
    g
}

/// Draw on back end `b`, the draw `f` issues.
fn on(b: &'static YakoglBackend, f: impl FnOnce()) -> Drawn {
    // SAFETY: the tests are serialised by `context`.
    unsafe { yakogl::backend::g_backend = b };
    f();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        yakogl::backend::g_backend = &RAW;
    }
    let mut all = DRAWS.lock().unwrap();
    assert_eq!(all.len(), 1, "one draw reached the back end");
    all.pop().unwrap()
}

/* ---- programs and arrays --------------------------------------------------- */

fn shader(kind: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// A linked program; `names` bound to locations 0, 1, ...
fn program(vs: &str, fs: &str, names: &[&str]) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        for (i, n) in names.iter().enumerate() {
            let n = CString::new(*n).unwrap();
            glBindAttribLocation(p, i as GLuint, n.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

/// One float input `a` copied to the varying `v`.
const VS_FLOAT: &str = "attribute vec4 a; varying vec4 v; void main() { v = a; gl_Position = a; }";
const FS_FLOAT: &str = "precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }";
const VS_INT: &str = "#version 300 es\nin ivec4 a; flat out ivec4 v; void main() { v = a; gl_Position = vec4(0.0); }";
const FS_INT: &str =
    "#version 300 es\nprecision mediump float; flat in ivec4 v; out vec4 o; void main() { o = vec4(v); }";
const VS_UINT: &str = "#version 300 es\nin uvec4 a; flat out uvec4 v; void main() { v = a; gl_Position = vec4(0.0); }";
const FS_UINT: &str =
    "#version 300 es\nprecision mediump float; flat in uvec4 v; out vec4 o; void main() { o = vec4(v); }";

/// How an array is declared.
#[derive(Clone, Copy, Debug)]
struct Array {
    index: GLuint,
    size: GLint,
    ty: GLenum,
    normalized: bool,
    /// glVertexAttribIPointer
    integer: bool,
    stride: GLsizei,
    offset: usize,
}

impl Array {
    fn set(&self) {
        let off = self.offset as *const c_void;
        // SAFETY: plain GL calls; a buffer object is bound.
        unsafe {
            if self.integer {
                glVertexAttribIPointer(self.index, self.size, self.ty, self.stride, off);
            } else {
                glVertexAttribPointer(self.index, self.size, self.ty, self.normalized as GLboolean, self.stride, off);
            }
            glEnableVertexAttribArray(self.index);
        }
    }

    /// The format the variant is keyed with for this array.
    fn format(&self) -> VtxFormat {
        use yakogl::shaderc::*;
        let kind = match self.ty {
            GL_BYTE => VTX_BYTE,
            GL_UNSIGNED_BYTE => VTX_UBYTE,
            GL_SHORT => VTX_SHORT,
            GL_UNSIGNED_SHORT => VTX_USHORT,
            GL_INT => VTX_INT,
            GL_UNSIGNED_INT => VTX_UINT,
            GL_FIXED => VTX_FIXED,
            GL_HALF_FLOAT => VTX_HALF,
            GL_FLOAT => VTX_FLOAT,
            GL_INT_2_10_10_10_REV => VTX_INT_2_10_10_10,
            GL_UNSIGNED_INT_2_10_10_10_REV => VTX_UINT_2_10_10_10,
            _ => unreachable!(),
        };
        VtxFormat::new(kind, self.size as u8, self.normalized, self.integer)
    }

    fn element_bytes(&self) -> usize {
        self.format().element_bytes() as usize
    }
}

/// A buffer object holding `data`, bound to `target`.
fn buffer(target: GLenum, data: &[u8]) -> GLuint {
    // SAFETY: plain GL calls; `data` outlives glBufferData.
    unsafe {
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, data.len() as GLsizeiptr, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
        b
    }
}

/// Bytes for `n` elements of `arr` at its offset and stride: a varied
/// pattern with the extremes of every byte, the rest of each stride the
/// marker 0x5A.
fn fill(arr: &Array, n: usize, seed: u8) -> Vec<u8> {
    let step = if arr.stride == 0 { arr.element_bytes() } else { arr.stride as usize };
    let mut data = vec![0x5Au8; arr.offset + step * n];
    let pattern = [0x00u8, 0xFF, 0x80, 0x7F, 0x01, 0xFE, 0x3C, 0xC3, 0x55, 0xAA, 0x10, 0xEF, 0x7E, 0x81, 0x00, 0x40];
    for v in 0..n {
        for k in 0..arr.element_bytes() {
            let at = arr.offset + v * step + k;
            data[at] = pattern[(v * 7 + k * 3 + seed as usize) % pattern.len()];
        }
        if arr.ty == GL_HALF_FLOAT {
            /* keep each half a number: a NaN payload is the decode's to keep
             * (half_floats_decode_bit_for_bit), not this sweep's */
            for k in (0..arr.element_bytes()).step_by(2) {
                data[arr.offset + v * step + k + 1] &= 0x7B;
            }
        }
    }
    data
}

/// Units in the last place a decoded value may be from the CPU's: one for a
/// normalized integer component, none otherwise.
fn ulps(arr: &Array) -> u32 {
    let int = !matches!(arr.ty, GL_FIXED | GL_HALF_FLOAT | GL_FLOAT);
    u32::from(arr.normalized && int)
}

fn close(got: u32, want: u32, ulps: u32) -> bool {
    if got == want {
        return true;
    }
    let (g, w) = (f32::from_bits(got), f32::from_bits(want));
    g.is_sign_negative() == w.is_sign_negative() && (got as i64 - want as i64).unsigned_abs() <= u64::from(ulps)
}

/// The vertex shader of each input type.
fn sources(arr: &Array) -> (&'static str, &'static str) {
    match (arr.integer, matches!(arr.ty, GL_BYTE | GL_SHORT | GL_INT)) {
        (false, _) => (VS_FLOAT, FS_FLOAT),
        (true, true) => (VS_INT, FS_INT),
        (true, false) => (VS_UINT, FS_UINT),
    }
}

/// Checks that the raw draw `raw` of `arr` (input `a`, output `v` of `vs`)
/// decodes vertices `which` to the rows the CPU converted in `cpu` (rows of
/// `comps` dwords, vertex i at row i).
fn check_decoded(what: &str, vs: &str, arr: &Array, raw: &Fetch, cpu: &Fetch, comps: usize, which: &[usize]) {
    let f = arr.format();
    for &v in which {
        let got = eval_decoded(vs, &[("a", f, raw.words[v])], "v");
        for (c, (&got, &want)) in got.iter().zip(&cpu.rows[v * comps..(v + 1) * comps]).enumerate() {
            assert!(
                close(got, want, ulps(arr)),
                "{what}: vertex {v} component {c}: decoded {got:#010x} ({}), the CPU converted {want:#010x} ({})",
                f32::from_bits(got),
                f32::from_bits(want)
            );
        }
    }
}

/// The source types and sizes of the build's API: ES 2.0's, and ES 3.0's
/// (half, 32-bit integers, the packed types, glVertexAttribIPointer) in an
/// ES 3.0 build. GL_FLOAT is here narrower than the vec4 input only: a
/// four-component float array is fetched as it lies, as before.
fn formats() -> Vec<(GLenum, GLint, bool, bool)> {
    let mut out = Vec::new();
    let mut types = vec![GL_BYTE, GL_UNSIGNED_BYTE, GL_SHORT, GL_UNSIGNED_SHORT, GL_FIXED, GL_FLOAT];
    if !yakogl::REPORT_ES2 {
        types.extend([GL_HALF_FLOAT, GL_INT, GL_UNSIGNED_INT]);
    }
    for ty in types {
        for size in 1..=4 {
            if ty == GL_FLOAT && size == 4 {
                continue;
            }
            for normalized in [false, true] {
                if normalized && matches!(ty, GL_FIXED | GL_FLOAT | GL_HALF_FLOAT) {
                    continue;
                }
                out.push((ty, size, normalized, false));
            }
        }
    }
    if !yakogl::REPORT_ES2 {
        for ty in [GL_INT_2_10_10_10_REV, GL_UNSIGNED_INT_2_10_10_10_REV] {
            for normalized in [false, true] {
                out.push((ty, 4, normalized, false));
            }
        }
        for ty in [GL_BYTE, GL_UNSIGNED_BYTE, GL_SHORT, GL_UNSIGNED_SHORT, GL_INT, GL_UNSIGNED_INT] {
            for size in 1..=4 {
                /* a four-component 32-bit integer array is fetched as it lies */
                if size == 4 && matches!(ty, GL_INT | GL_UNSIGNED_INT) {
                    continue;
                }
                out.push((ty, size, false, true));
            }
        }
    }
    out
}

const VERTS: usize = 5;

/// Every source format, tight at offset 0 and strided at an odd offset,
/// drawn with glDrawArrays: the array is read in place as raw words (the
/// element's dwords, at the array's own offset and stride), the draw's
/// vertex shader is the variant keyed with its format, and that shader
/// decodes each vertex to the row the CPU converts.
#[test]
fn every_format_is_read_in_place_and_decodes_as_the_cpu_converts() {
    let _g = context();
    ELEMENTS.store(VERTS, Ordering::Relaxed);
    let mut checked = 0;
    for (ty, size, normalized, integer) in formats() {
        let tight = Array { index: 0, size, ty, normalized, integer, stride: 0, offset: 0 };
        let elem = tight.element_bytes();
        /* an offset and a stride that are not multiples of four */
        let strided = Array { stride: (elem + 3) as GLsizei, offset: 1 + (elem & 1), ..tight };
        for (k, arr) in [tight, strided].iter().enumerate() {
            let what = format!("{ty:#x} size {size} normalized {normalized} integer {integer} layout {k}");
            let (vs, fs) = sources(arr);
            let p = program(vs, fs, &["a"]);
            let data = fill(arr, VERTS, k as u8);
            let b = buffer(GL_ARRAY_BUFFER, &data);
            arr.set();
            // SAFETY: plain GL calls.
            unsafe { glUseProgram(p) };
            let draw = || unsafe { glDrawArrays(GL_POINTS, 0, VERTS as GLsizei) };
            let raw = on(&RAW, draw);
            let cpu = on(&CONVERT, draw);
            // SAFETY: plain GL calls.
            unsafe {
                glDeleteBuffers(1, &b);
                glUseProgram(0);
                glDeleteProgram(p);
            }
            let f = &raw.attribs[0];
            assert_eq!(f.format, GLES_ATTRIBF_RAW, "{what}: raw words");
            assert!(f.rows.is_empty(), "{what}: in place, not converted");
            assert_eq!(f.components as u32, arr.format().dwords(), "{what}: the element's dwords");
            let step = if arr.stride == 0 { elem } else { arr.stride as usize };
            assert_eq!(f.stride as usize, step, "{what}: the array's stride");
            // SAFETY: host test: the in-place address is the buffer's CPU
            // address, and the host OSAL never frees.
            let held = unsafe { core::slice::from_raw_parts(f.at as *const u8, elem) };
            assert_eq!(held, &data[arr.offset..arr.offset + elem], "{what}: the array's offset");
            assert_eq!(raw.vtx_key.at(0), arr.format(), "{what}: the variant's key");
            assert_ne!(raw.vs, cpu.vs, "{what}: the draw takes the variant");
            assert_ne!(raw.code, cpu.code, "{what}: the variant's code decodes");
            assert_eq!(f.per_instance, 0, "{what}: per vertex");
            assert_eq!((cpu.attribs[0].format, cpu.vtx_key), (0, VtxKey::NONE), "{what}: the oracle converts");
            check_decoded(&what, vs, arr, f, &cpu.attribs[0], 4, &(0..VERTS).collect::<Vec<_>>());
            checked += 1;
        }
    }
    let want = if yakogl::REPORT_ES2 { 2 * 39 } else { 2 * 85 };
    assert_eq!(checked, want, "the formats swept");
}

/// The Mapbox line layer's layout (issue #29188): a_pos_normal as shorts
/// and a_data as four unsigned bytes, interleaved in one buffer, drawn
/// indexed from an UNSIGNED_SHORT element buffer. Both arrays are read in
/// place and decoded, and the element buffer is handed over in place: the
/// draw reads neither the indices nor the vertices on the CPU. The old path
/// converted both arrays and read the indices for their range.
#[test]
fn a_mapbox_line_layout_reads_vertices_and_indices_in_place() {
    let _g = context();
    const VS: &str = "attribute vec2 a_pos_normal; attribute vec4 a_data; varying vec4 v; varying vec4 w; \
                      void main() { v = vec4(a_pos_normal, 0.0, 1.0); w = a_data; gl_Position = v + w; }";
    const VS4: &str = "attribute vec4 a_pos_normal; attribute vec4 a_data; varying vec4 v; varying vec4 w; \
                       void main() { v = a_pos_normal; w = a_data; gl_Position = v + w; }";
    const FS: &str = "precision mediump float; varying vec4 v; varying vec4 w; void main() { gl_FragColor = v + w; }";
    const N: usize = 8;
    ELEMENTS.store(N, Ordering::Relaxed);
    for (vs, pos_size) in [(VS, 2), (VS4, 4)] {
        let stride = 2 * pos_size as usize + 4;
        let pos = Array {
            index: 0,
            size: pos_size,
            ty: GL_SHORT,
            normalized: false,
            integer: false,
            stride: stride as GLsizei,
            offset: 0,
        };
        let data_arr = Array { index: 1, size: 4, ty: GL_UNSIGNED_BYTE, offset: 2 * pos_size as usize, ..pos };
        let mut data = fill(&pos, N, 1);
        let bytes = fill(&data_arr, N, 2);
        for v in 0..N {
            let at = data_arr.offset + v * stride;
            data[at..at + 4].copy_from_slice(&bytes[at..at + 4]);
        }
        /* two indices before the draw's: it starts at byte 4 */
        let indices: Vec<u8> =
            [9u16, 9, 1, 2, 3, 3, 2, 4, 5, 6, 7, 7, 6, 1].iter().flat_map(|i| i.to_le_bytes()).collect();
        let p = program(vs, FS, &["a_pos_normal", "a_data"]);
        let vb = buffer(GL_ARRAY_BUFFER, &data);
        pos.set();
        data_arr.set();
        let ib = buffer(GL_ELEMENT_ARRAY_BUFFER, &indices);
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(p) };
        let draw = || unsafe { glDrawElements(GL_TRIANGLES, 12, GL_UNSIGNED_SHORT, 4 as *const c_void) };
        let calls = VARIANT_CALLS.load(Ordering::Relaxed);
        let raw = on(&RAW, draw);
        /* draw_elements asks for it before the draw is built, and the
         * build finds it */
        assert_eq!(VARIANT_CALLS.load(Ordering::Relaxed), calls + 1, "one compile of the variant");
        let cpu = on(&CONVERT, draw);
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteBuffers(1, &vb);
            glDeleteBuffers(1, &ib);
            glUseProgram(0);
            glDeleteProgram(p);
        }
        let what = format!("a_pos_normal x{pos_size}");
        assert!(!raw.index_cpu && raw.index_buf_gpu != 0, "{what}: the element buffer is used in place");
        assert!(cpu.index_cpu, "{what}: the old path read the indices on the CPU");
        assert_ne!(raw.code, cpu.code, "{what}: the variant's code decodes");
        assert_eq!(raw.attribs.len(), 2, "{what}");
        for (i, (arr, name, out)) in [(pos, "a_pos_normal", "v"), (data_arr, "a_data", "w")].iter().enumerate() {
            let f = &raw.attribs[i];
            assert_eq!(
                (f.format, f.components, f.stride as usize),
                (GLES_ATTRIBF_RAW, arr.format().dwords() as u8, stride),
                "{what}: {name} in place"
            );
            assert_eq!(raw.vtx_key.at(i as u8), arr.format(), "{what}: {name}'s key");
            /* the indexed vertices 1..=7, from the raw words of each */
            let comps = arr.size as usize;
            let cpu_rows = &cpu.attribs[i];
            assert_eq!(cpu_rows.components as usize, if i == 0 { pos_size as usize } else { 4 });
            for v in 1..N {
                let words: Vec<(&str, VtxFormat, [u32; 4])> = vec![
                    ("a_pos_normal", pos.format(), raw.attribs[0].words[v]),
                    ("a_data", data_arr.format(), raw.attribs[1].words[v]),
                ];
                let got = eval_decoded(vs, &words, out);
                let row = v * cpu_rows.components as usize;
                assert_eq!(got[..comps], cpu_rows.rows[row..row + comps], "{what}: {name} vertex {v}");
            }
        }
    }
}

/// The variant is compiled once and kept: the next draw from the same
/// layout takes the same shader and compiles nothing.
#[test]
fn the_variant_is_compiled_once_per_layout() {
    let _g = context();
    ELEMENTS.store(0, Ordering::Relaxed);
    let arr = Array { index: 0, size: 2, ty: GL_SHORT, normalized: true, integer: false, stride: 0, offset: 0 };
    let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
    let b = buffer(GL_ARRAY_BUFFER, &fill(&arr, 4, 0));
    arr.set();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(p) };
    let draw = || unsafe { glDrawArrays(GL_POINTS, 0, 4) };
    let calls = VARIANT_CALLS.load(Ordering::Relaxed);
    let first = on(&RAW, draw);
    assert_eq!(VARIANT_CALLS.load(Ordering::Relaxed), calls + 1, "the first draw asks for the variant");
    let records = yakogl::shaderc::online::backend::stats().0;
    let again: Vec<Drawn> = (0..3).map(|_| on(&RAW, draw)).collect();
    assert_eq!(VARIANT_CALLS.load(Ordering::Relaxed), calls + 1, "the next draws keep it");
    assert_eq!(yakogl::shaderc::online::backend::stats().0, records, "no compile after the first draw");
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &b);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert_eq!(first.attribs[0].format, GLES_ATTRIBF_RAW);
    for d in &again {
        assert_eq!(d.vs, first.vs, "the same variant");
        assert_eq!(d.vtx_key, first.vtx_key);
    }
}

/// A draw works its vertex-input key out once: glDrawElements asks for it
/// before it reads the indices and hands it to the draw's build, and
/// glDrawArrays, which reads no indices, works it out in the build.
#[test]
fn a_draw_works_its_vertex_input_key_out_once() {
    let _g = context();
    ELEMENTS.store(4, Ordering::Relaxed);
    let arr = Array { index: 0, size: 2, ty: GL_SHORT, normalized: true, integer: false, stride: 0, offset: 0 };
    let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
    let b = buffer(GL_ARRAY_BUFFER, &fill(&arr, 4, 0));
    let indices: Vec<u8> = [0u16, 1, 2, 3].iter().flat_map(|i| i.to_le_bytes()).collect();
    let ib = buffer(GL_ELEMENT_ARRAY_BUFFER, &indices);
    arr.set();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(p) };
    let elements = || unsafe { glDrawElements(GL_POINTS, 4, GL_UNSIGNED_SHORT, core::ptr::null()) };
    let arrays = || unsafe { glDrawArrays(GL_POINTS, 0, 4) };
    on(&RAW, elements); /* the variant is compiled */
    for (what, draw) in [("glDrawElements", &elements as &dyn Fn()), ("glDrawArrays", &arrays)] {
        let keys = vertex_keys_computed();
        let drawn = on(&RAW, draw);
        assert_eq!(vertex_keys_computed().wrapping_sub(keys), 1, "{what}: one key a draw");
        assert_eq!(drawn.attribs[0].format, GLES_ATTRIBF_RAW, "{what}: and the array is read in place");
        assert_eq!(drawn.vtx_key.at(0), arr.format(), "{what}");
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &b);
        glDeleteBuffers(1, &ib);
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/// In one draw: a client array and a disabled attribute keep their CPU
/// paths (converted rows, the current value), a four-component float array
/// is fetched as it lies, and a short array beside them is read raw. Only
/// the raw one is keyed. An indexed draw with a client array still reads
/// the indices on the CPU, for the client array's range.
#[test]
fn client_arrays_and_constants_keep_their_paths_beside_a_raw_array() {
    let _g = context();
    const VS: &str = "attribute vec4 a; attribute vec4 b; attribute vec4 c; attribute vec4 d; \
                      varying vec4 v; void main() { v = a + b + c + d; gl_Position = v; }";
    ELEMENTS.store(3, Ordering::Relaxed);
    let p = program(VS, FS_FLOAT, &["a", "b", "c", "d"]);
    let short = Array { index: 0, size: 3, ty: GL_SHORT, normalized: true, integer: false, stride: 0, offset: 0 };
    let floats: Vec<u8> = (0..12).flat_map(|i| (i as f32).to_le_bytes()).collect();
    let vb = buffer(GL_ARRAY_BUFFER, &[fill(&short, 3, 0), floats].concat());
    short.set();
    let client: Vec<i16> = vec![1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6];
    let ib = buffer(GL_ELEMENT_ARRAY_BUFFER, &[0u8, 0, 1, 0, 2, 0]);
    // SAFETY: plain GL calls; the client arrays outlive the draws.
    unsafe {
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, 18 as *const c_void);
        glEnableVertexAttribArray(1);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(2, 4, GL_SHORT, 0, 0, client.as_ptr() as *const c_void);
        glEnableVertexAttribArray(2);
        glVertexAttrib4f(3, 0.25, 0.5, 0.75, 1.0);
        glUseProgram(p);
    }
    for indexed in [false, true] {
        let draw = || unsafe {
            if indexed {
                glDrawElements(GL_POINTS, 3, GL_UNSIGNED_SHORT, core::ptr::null());
            } else {
                glDrawArrays(GL_POINTS, 0, 3);
            }
        };
        let d = on(&RAW, draw);
        let what = if indexed { "indexed" } else { "arrays" };
        let f: Vec<(u8, u8, bool)> = d.attribs.iter().map(|a| (a.format, a.stride as u8, a.rows.is_empty())).collect();
        assert_eq!(
            f,
            vec![(GLES_ATTRIBF_RAW, 6, true), (0, 16, true), (0, 16, false), (0, 0, false)],
            "{what}: raw, float in place, converted client array, constant"
        );
        assert_eq!(d.attribs[3].rows, [0.25f32, 0.5, 0.75, 1.0].map(f32::to_bits), "{what}: the current value");
        assert_eq!(d.attribs[2].rows[..4], [1.0f32, -1.0, 2.0, -2.0].map(f32::to_bits), "{what}: the client array");
        let mut want = VtxKey::NONE;
        want.set(0, short.format());
        assert_eq!(d.vtx_key, want, "{what}: only the buffer's short array is keyed");
        if indexed {
            assert!(d.index_cpu, "a client array's range needs the element buffer read");
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &vb);
        glDeleteBuffers(1, &ib);
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/// The fetch moves whole dwords: three bytes of the last element take a
/// fourth from past the data store. Read raw when that byte lies in the
/// buffer's allocation (rounded to a page, as on the board), converted on
/// the CPU when the allocation ends with the data store.
#[test]
fn the_last_dword_needs_room_in_the_allocation() {
    let _g = context();
    ELEMENTS.store(0, Ordering::Relaxed);
    let arr = Array { index: 0, size: 3, ty: GL_UNSIGNED_BYTE, normalized: true, integer: false, stride: 0, offset: 0 };
    let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
    for (round, want) in [(true, GLES_ATTRIBF_RAW), (false, 0)] {
        ROUND_TO_PAGE.store(round, Ordering::Relaxed);
        let b = buffer(GL_ARRAY_BUFFER, &fill(&arr, 4, 0));
        arr.set();
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(p) };
        let d = on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 4) });
        assert_eq!(d.attribs[0].format, want, "allocation rounded to a page: {round}");
        // SAFETY: plain GL calls.
        unsafe { glDeleteBuffers(1, &b) };
    }
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/// ES 3.0: a per-instance array is read raw too (one element per instance,
/// the divisor the back end divides by), and primitive restart still reads
/// the indices on the CPU (to find the restart index) while the arrays stay
/// raw.
#[cfg(not(feature = "report-es2"))]
#[test]
fn instanced_arrays_and_primitive_restart_beside_raw_arrays() {
    let _g = context();
    ELEMENTS.store(2, Ordering::Relaxed);
    let arr = Array { index: 0, size: 2, ty: GL_BYTE, normalized: true, integer: false, stride: 0, offset: 0 };
    let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
    let b = buffer(GL_ARRAY_BUFFER, &fill(&arr, 4, 0));
    arr.set();
    let ib = buffer(GL_ELEMENT_ARRAY_BUFFER, &[0u8, 0, 1, 0, 0xFF, 0xFF, 2, 0, 3, 0]);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glVertexAttribDivisor(0, 1);
    }
    let raw = on(&RAW, || unsafe { glDrawArraysInstanced(GL_POINTS, 0, 1, 2) });
    let cpu = on(&CONVERT, || unsafe { glDrawArraysInstanced(GL_POINTS, 0, 1, 2) });
    let f = &raw.attribs[0];
    assert_eq!((f.format, f.per_instance, f.stride), (GLES_ATTRIBF_RAW, 1, 2), "per instance, raw");
    check_decoded("instanced", VS_FLOAT, &arr, f, &cpu.attribs[0], 4, &[0, 1]);
    // SAFETY: plain GL calls.
    unsafe {
        glVertexAttribDivisor(0, 0);
        glEnable(GL_PRIMITIVE_RESTART_FIXED_INDEX);
    }
    let d = on(&RAW, || unsafe { glDrawElements(GL_POINTS, 5, GL_UNSIGNED_SHORT, core::ptr::null()) });
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_PRIMITIVE_RESTART_FIXED_INDEX);
        glDeleteBuffers(1, &b);
        glDeleteBuffers(1, &ib);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert!(d.index_cpu, "primitive restart reads the element buffer on the CPU");
    assert_eq!(d.attribs[0].format, GLES_ATTRIBF_RAW, "the array stays raw");
    assert_eq!(d.vtx_key.at(0), arr.format());
}

/// A program whose draws key no array takes no variant block: a float
/// array as wide as its input, a client array, a constant. Its first keyed
/// draw takes one.
#[test]
fn a_program_without_keyed_arrays_takes_no_variant_block() {
    let _g = context();
    ELEMENTS.store(0, Ordering::Relaxed);
    let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
    let floats: Vec<u8> = (0..16).flat_map(|i| (i as f32).to_le_bytes()).collect();
    let client: Vec<i16> = vec![1, 2, 3, 4, 5, 6, 7, 8];
    let blocks = live_variant_blocks();
    let b = buffer(GL_ARRAY_BUFFER, &floats);
    // SAFETY: plain GL calls; the client array outlives the draws.
    unsafe {
        glUseProgram(p);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(0);
    }
    on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 4) });
    // SAFETY: as above.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_SHORT, 0, 0, client.as_ptr() as *const c_void);
    }
    on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 2) });
    // SAFETY: as above.
    unsafe { glDisableVertexAttribArray(0) };
    on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 2) });
    assert_eq!(live_variant_blocks(), blocks, "no keyed draw, no block");
    let arr = Array { index: 0, size: 2, ty: GL_SHORT, normalized: false, integer: false, stride: 0, offset: 0 };
    let b2 = buffer(GL_ARRAY_BUFFER, &fill(&arr, 4, 0));
    arr.set();
    let d = on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 4) });
    assert_eq!(d.attribs[0].format, GLES_ATTRIBF_RAW);
    assert_eq!(live_variant_blocks(), blocks + 1, "the first keyed draw takes one");
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &b);
        glDeleteBuffers(1, &b2);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert_eq!(live_variant_blocks(), blocks, "and the program's deletion gives it back");
}

/// Deleting a program gives back everything its variants held: the block,
/// and the GPU memory of their code (the OSAL's live allocations return to
/// what they were before the program existed).
#[test]
fn deleting_a_program_gives_its_variants_back() {
    let _g = context();
    ELEMENTS.store(0, Ordering::Relaxed);
    let arr = Array { index: 0, size: 3, ty: GL_UNSIGNED_BYTE, normalized: true, integer: false, stride: 0, offset: 0 };
    let cycle = || {
        let p = program(VS_FLOAT, FS_FLOAT, &["a"]);
        /* two layouts over one buffer: both slots used */
        let wider = Array { size: 4, ..arr };
        let b = buffer(GL_ARRAY_BUFFER, &fill(&wider, 4, 0));
        arr.set();
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(p) };
        let one = on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 4) });
        wider.set();
        let two = on(&RAW, || unsafe { glDrawArrays(GL_POINTS, 0, 4) });
        assert_ne!(one.vs, two.vs, "two variants");
        // SAFETY: plain GL calls.
        unsafe {
            glDisableVertexAttribArray(0);
            glDeleteBuffers(1, &b);
            glUseProgram(0);
            glDeleteProgram(p);
        }
    };
    /* once to settle what the context keeps for good (staging, scratch) */
    cycle();
    let (blocks, gpu) = (live_variant_blocks(), LIVE_GPU.load(Ordering::Relaxed));
    cycle();
    assert_eq!(live_variant_blocks(), blocks, "the block is given back");
    assert_eq!(LIVE_GPU.load(Ordering::Relaxed), gpu, "the variants' code is freed");
}

/// Attribute names longer than the 32-byte record field (issue #29187):
/// a packed SHORT array behind a 48-character name and an UNSIGNED_BYTE
/// one behind a 40-character name that shares its first 40 characters,
/// bound in the reverse of their declaration order, drawn indexed. Each
/// name is bound by its whole name (the two share the 31 bytes a field
/// keeps), and the variant is keyed and decoded by the vertex shader's
/// input location (here the declaration order; `attrib_app_index` takes
/// each to its bound index): each input gets its own array's format, and
/// the decode equals the CPU rows.
#[test]
fn long_named_packed_attributes_are_keyed_and_decoded_by_their_locations() {
    let _g = context();
    let short_name = format!("a_{}", "x".repeat(38));
    let pos_name = format!("{short_name}_normal0");
    assert_eq!((short_name.len(), pos_name.len()), (40, 48));
    let vs = format!(
        "attribute vec2 {pos_name}; attribute vec4 {short_name}; varying vec4 v; varying vec4 w; \
         void main() {{ v = vec4({pos_name}, 0.0, 1.0); w = {short_name}; gl_Position = v + w; }}"
    );
    const FS: &str = "precision mediump float; varying vec4 v; varying vec4 w; void main() { gl_FragColor = v + w; }";
    const N: usize = 8;
    ELEMENTS.store(N, Ordering::Relaxed);
    let stride = 8usize;
    /* the long SHORT name at location 1, the other at 0 */
    let pos = Array {
        index: 1,
        size: 2,
        ty: GL_SHORT,
        normalized: false,
        integer: false,
        stride: stride as GLsizei,
        offset: 0,
    };
    let data_arr = Array { index: 0, size: 4, ty: GL_UNSIGNED_BYTE, offset: 4, ..pos };
    let mut data = fill(&pos, N, 3);
    let bytes = fill(&data_arr, N, 4);
    for v in 0..N {
        let at = data_arr.offset + v * stride;
        data[at..at + 4].copy_from_slice(&bytes[at..at + 4]);
    }
    let indices: Vec<u8> = [1u16, 2, 3, 3, 2, 4, 5, 6, 7].iter().flat_map(|i| i.to_le_bytes()).collect();
    let p = program(&vs, FS, &[short_name.as_str(), pos_name.as_str()]);
    let at = |n: &str| {
        let n = CString::new(n).unwrap();
        // SAFETY: plain GL call; a NUL-terminated name.
        unsafe { glGetAttribLocation(p, n.as_ptr()) }
    };
    assert_eq!((at(&short_name), at(&pos_name)), (0, 1), "each name where it was bound");
    let vb = buffer(GL_ARRAY_BUFFER, &data);
    pos.set();
    data_arr.set();
    let ib = buffer(GL_ELEMENT_ARRAY_BUFFER, &indices);
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(p) };
    let draw = || unsafe { glDrawElements(GL_TRIANGLES, 9, GL_UNSIGNED_SHORT, core::ptr::null()) };
    let raw = on(&RAW, draw);
    let cpu = on(&CONVERT, draw);
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteBuffers(1, &vb);
        glDeleteBuffers(1, &ib);
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert!(!raw.index_cpu && raw.index_buf_gpu != 0, "the element buffer is used in place");
    assert_ne!(raw.code, cpu.code, "the variant's code decodes");
    /* by the shader's input: the long SHORT name is declared first */
    assert_eq!(raw.vtx_key.at(0), pos.format(), "{pos_name} is keyed as the SHORT array");
    assert_eq!(raw.vtx_key.at(1), data_arr.format(), "{short_name} is keyed as the UNSIGNED_BYTE array");
    assert_eq!(raw.attribs.len(), 2);
    /* the fetches, told apart by where they read: the SHORT array at the
     * vertex's byte 0, the UNSIGNED_BYTE one at byte 4 */
    let base = raw.attribs.iter().map(|f| f.at).min().unwrap();
    let fetch = |arr: &Array| raw.attribs.iter().position(|f| f.at == base + arr.offset as u64).expect("its fetch");
    for (arr, name, out) in [(pos, pos_name.as_str(), "v"), (data_arr, short_name.as_str(), "w")] {
        let i = fetch(&arr);
        let f = &raw.attribs[i];
        assert_eq!((f.format, f.components, f.stride as usize), (GLES_ATTRIBF_RAW, 1, stride), "{name} in place");
        let comps = arr.size as usize;
        let cpu_rows = &cpu.attribs[i];
        for v in 1..N {
            let words: Vec<(&str, VtxFormat, [u32; 4])> = vec![
                (pos_name.as_str(), pos.format(), raw.attribs[fetch(&pos)].words[v]),
                (short_name.as_str(), data_arr.format(), raw.attribs[fetch(&data_arr)].words[v]),
            ];
            let got = eval_decoded(&vs, &words, out);
            let row = v * cpu_rows.components as usize;
            assert_eq!(got[..comps], cpu_rows.rows[row..row + comps], "{name} vertex {v}");
        }
    }
}
