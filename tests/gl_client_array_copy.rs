// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Client-side vertex arrays (glmark2's build:use-vbo=false): `convert_attrib`
//! copies a float array that already is the layout the back end fetches row
//! by row (one copy when tightly packed, one per vertex otherwise) instead of
//! converting each component.
//!
//! The stand-in back end records, at draw time, the bytes of the attribute's
//! arena scratch (`GlesDraw::attribs[0].cpu`). Each case is drawn with the
//! fast path on and off (`CLIENT_COPY_FAST`): the bytes must be equal, and
//! equal to the rows the GL gives. A type that needs converting (normalized
//! ubyte, short) or an array narrower than the input must not take the fast
//! path (`CLIENT_COPY_FAST_ARRAYS` does not move). The timing test prints;
//! it asserts nothing about time.
//!
//! Where the staging lives (issue #35149): a back end that copies the staged
//! bytes itself (`GLES_ATTRIBF_STAGED_ON_HEAP`) finds them in heap memory,
//! outside every `gpu_alloc` range, because the boards map GPU memory
//! uncached; one without the bit finds them in GPU memory at `buffer_gpu` /
//! `index_buf_gpu`. With `gpu-vivante` the back end behind the recorder is the
//! real one, and the bytes its command stream makes the GPU fetch are checked
//! too; the slices the finding rests on are
//! tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7 and
//! tools/cts/log/2026-12-25-x2-glmark2-8316b958.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_client_array_copy -- --nocapture
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_client_array_copy
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
#[cfg(feature = "gpu-vivante")]
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the model: what the back end got of each draw ------------------------ */

static ARENA: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

/// One `gpu_alloc`: its device address, its host address, its size. Never
/// taken back, so an address stays recognisable after a free.
#[derive(Clone, Copy)]
struct Block {
    gpu: u64,
    cpu: usize,
    size: usize,
}
static BLOCKS: Mutex<Vec<Block>> = Mutex::new(Vec::new());

fn blocks() -> MutexGuard<'static, Vec<Block>> {
    BLOCKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Does `p` point into GPU memory?
fn in_gpu_memory(p: usize) -> bool {
    blocks().iter().any(|b| (b.cpu..b.cpu + b.size).contains(&p))
}

/// `len` bytes of GPU memory at device address `gpu`.
fn gpu_bytes(gpu: u64, len: usize) -> Vec<u8> {
    let b = *blocks()
        .iter()
        .find(|b| (b.gpu..b.gpu + b.size as u64).contains(&gpu))
        .unwrap_or_else(|| panic!("{gpu:#x} is in no GPU allocation"));
    let at = (gpu - b.gpu) as usize;
    assert!(at + len <= b.size, "{len} bytes at {gpu:#x} run past the allocation");
    // SAFETY: inside a leaked allocation.
    unsafe { core::slice::from_raw_parts((b.cpu + at) as *const u8, len) }.to_vec()
}

/// Where a draw's staged data was: the CPU pointer, its bytes, and the device
/// address the GL core gave with it.
#[derive(Clone)]
struct Staged {
    cpu: usize,
    gpu: u64,
    bytes: Vec<u8>,
}

impl Staged {
    /// # Safety
    /// `cpu` is null or holds `n` bytes.
    unsafe fn of(cpu: *const c_void, n: u32, gpu: u64) -> Staged {
        let bytes = if cpu.is_null() {
            Vec::new()
        } else {
            // SAFETY: the caller's contract.
            unsafe { core::slice::from_raw_parts(cpu as *const u8, n as usize) }.to_vec()
        };
        Staged { cpu: cpu as usize, gpu, bytes }
    }
}

/// The last draw's staged attributes, and its indices last.
static STAGED: Mutex<Vec<Staged>> = Mutex::new(Vec::new());

unsafe extern "C" fn m_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    let mem = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice());
    let cpu = mem.as_mut_ptr() as *mut c_void;
    let mut b = blocks();
    /* each heap bumps through its own window, 4 KiB apart */
    let next = b.iter().filter(|b| b.gpu >= heap && b.gpu < heap + 0x1000_0000).map(|b| b.gpu + b.size as u64).max();
    let gpu = next.unwrap_or(heap + 0x1000).next_multiple_of(4096);
    b.push(Block { gpu, cpu: cpu as usize, size });
    *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_flush(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_invd(_cpu: *mut c_void, _n: usize) {}
/// Keep the arena bytes of the draw: the scratch is rewritten by the next.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let a = &d.attribs[0];
    assert!(d.num_attribs != 0 && !a.cpu.is_null() && a.cpu_bytes != 0, "the client array is staged in the arena");
    let mut staged: Vec<Staged> = d.attribs[..d.num_attribs as usize]
        .iter()
        .map(|a| Staged::of(a.cpu, a.cpu_bytes, a.buffer_gpu + u64::from(a.offset)))
        .collect();
    staged.push(Staged::of(d.index_cpu, d.index_bytes, d.index_buf_gpu));
    *STAGED.lock().unwrap_or_else(|e| e.into_inner()) = staged;
    let bytes = core::slice::from_raw_parts(a.cpu as *const u8, a.cpu_bytes as usize).to_vec();
    ARENA.lock().unwrap_or_else(|e| e.into_inner()).push(bytes);
    #[cfg(feature = "gpu-vivante")]
    return (yakogl::vivante::backend::yakogl_backend_vivante.draw.unwrap())(d);
    #[cfg(not(feature = "gpu-vivante"))]
    0
}

/* ---- the GPU: the last value written to each register ------------------------ */

#[cfg(feature = "gpu-vivante")]
static REGS: Mutex<BTreeMap<u32, u32>> = Mutex::new(BTreeMap::new());
static FENCE: AtomicI64 = AtomicI64::new(0);

#[cfg(feature = "gpu-vivante")]
fn walk(kick: *const c_void) {
    use yakogl::vivante::kick::GcKick;
    use yakogl::vivante::regs::*;
    // SAFETY: the back end passes a live GcKick.
    let k = unsafe { *(kick as *const GcKick) };
    let words: Vec<u32> = gpu_bytes(k.stream_gpu, k.stream_bytes as usize)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_ne_bytes(*c))
        .collect();
    let mut regs = REGS.lock().unwrap_or_else(|e| e.into_inner());
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        i += match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    regs.insert((w & 0xffff) * 4 + 4 * k as u32, v);
                }
                1 + count
            }
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
}
#[cfg(not(feature = "gpu-vivante"))]
fn walk(_kick: *const c_void) {}

unsafe extern "C" fn m_submit(kick: *const c_void, _len: usize) -> i64 {
    walk(kick);
    FENCE.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCE.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, n: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && n == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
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
    cache_flush: Some(m_flush),
    cache_invd: Some(m_invd),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The back end the draws reach: a table that only records them.
#[cfg(not(feature = "gpu-vivante"))]
mod table {
    use super::*;
    use yakogl::backend::GlesHeap;

    unsafe extern "C" fn b_init() -> i32 {
        0
    }
    unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
        0x1000_0000
    }
    unsafe extern "C" fn b_flush() -> i32 {
        0
    }
    unsafe extern "C" fn b_finish() -> i32 {
        0
    }
    unsafe extern "C" fn b_kick_id() -> u32 {
        1
    }
    unsafe extern "C" fn b_kick_pending(_id: u32) -> bool {
        false
    }

    const fn table(native_attrib_formats: u32) -> YakoglBackend {
        YakoglBackend {
            name: c"gl-client-array-copy".as_ptr() as *const c_char,
            native_attrib_formats,
            rt_rgba8888_is_bgra: false,
            mip_level_align: 0,
            compressed_blocks_in_rows: false,
            native_layered_textures: false,
            front_facing_shader_variant: false,
            etc1_decoded_at_upload: false,
            init: Some(b_init),
            shutdown: None,
            draw: Some(b_draw),
            flush: Some(b_flush),
            finish: Some(b_finish),
            finish_previous: None,
            kick_id: Some(b_kick_id),
            kick_pending: Some(b_kick_pending),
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
        }
    }

    /// Reads the staged bytes where the GPU would (no capability bit).
    pub static BACKEND: YakoglBackend = table(0);
    /// Copies them from the CPU view, as every real back end does.
    pub static COPYING: YakoglBackend =
        table(yakogl::backend::gles_attribf_bit(yakogl::backend::GLES_ATTRIBF_STAGED_ON_HEAP));

    pub fn init() {}
}

/// The back end the draws reach: the Vivante one, its draws recorded.
#[cfg(feature = "gpu-vivante")]
mod table {
    use super::*;
    use yakogl::vivante::backend::{gc_init, yakogl_backend_vivante};

    pub static BACKEND: YakoglBackend = YakoglBackend { draw: Some(b_draw), ..yakogl_backend_vivante };

    pub fn init() {
        assert_eq!(gc_init(), 0, "gc_init");
    }
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static PROGRAM: OnceLock<GLuint> = OnceLock::new();

const VS: &str = "attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

fn program() -> GLuint {
    link(VS, &[c"a"])
}

/// `vs` with [`FS`], its attributes at locations 0, 1, ..
fn link(vs: &str, attribs: &[&core::ffi::CStr]) -> GLuint {
    let shader = |kind: GLenum, text: &str| -> GLuint {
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
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        for (i, a) in attribs.iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, a.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

/// The one context and its program.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &table::BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            table::init();
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    let prog = *PROGRAM.get_or_init(program);
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
        glUseProgram(prog);
    }
    ARENA.lock().unwrap_or_else(|e| e.into_inner()).clear();
    g
}

/* ---- the cases -------------------------------------------------------------- */

const VERTS: usize = 61;

#[derive(Clone, Copy)]
struct Layout {
    type_: GLenum,
    normalized: bool,
    /// Bytes of one component.
    tsz: usize,
    /// Components of the array.
    size: usize,
    /// Distance between vertices; 0 = tightly packed.
    stride: usize,
    /// Byte offset of the attribute in its vertex (interleaved).
    offset: usize,
}

impl Layout {
    fn elem(&self) -> usize {
        self.size * self.tsz
    }
    fn step(&self) -> usize {
        if self.stride == 0 {
            self.elem()
        } else {
            self.stride
        }
    }
    fn bytes(&self) -> usize {
        self.offset + (VERTS - 1) * self.step() + self.elem()
    }
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(37) ^ (i >> 3)) as u8).collect()
}

/// Finite floats, so no bit pattern is a NaN the comparison could trip on.
fn float_pattern(n: usize) -> Vec<u8> {
    (0..n / 4).flat_map(|i| (i as f32 * 0.37 - 5.0).to_ne_bytes()).collect()
}

/// Draw `VERTS` vertices of the client array `l` in `data`; returns the arena
/// bytes and whether the fast path took the array.
fn arena(l: Layout, data: &[u8], fast: bool) -> (Vec<u8>, bool) {
    assert!(data.len() >= l.bytes());
    CLIENT_COPY_FAST.store(fast, Ordering::Relaxed);
    let before = CLIENT_COPY_FAST_ARRAYS.load(Ordering::Relaxed);
    // SAFETY: plain GL calls; `data` outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(
            0,
            l.size as GLint,
            l.type_,
            if l.normalized { GL_TRUE_B } else { GL_FALSE_B },
            l.stride as GLsizei,
            data.as_ptr().add(l.offset) as *const c_void,
        );
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, VERTS as GLsizei);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        glDisableVertexAttribArray(0);
    }
    CLIENT_COPY_FAST.store(true, Ordering::Relaxed);
    let took = CLIENT_COPY_FAST_ARRAYS.load(Ordering::Relaxed) != before;
    (ARENA.lock().unwrap_or_else(|e| e.into_inner()).pop().expect("the draw reached the back end"), took)
}

/// Both paths write the same bytes, and they are `expect`'s rows (vec3 of
/// float32 per vertex, given the vertex's source bytes).
fn check(l: Layout, want_fast: bool, expect: impl Fn(&[u8]) -> [f32; 3]) {
    let _g = context();
    let data = if l.type_ == GL_FLOAT { float_pattern(l.bytes() + 16) } else { pattern(l.bytes() + 16) };
    let (a, took_a) = arena(l, &data, true);
    let (b, took_b) = arena(l, &data, false);
    assert!(!took_b, "the switch is off");
    assert_eq!(took_a, want_fast, "fast path taken");
    assert_eq!(a.len(), VERTS * 12);
    assert_eq!(a, b, "the arena bytes of both paths");
    for v in 0..VERTS {
        let want = expect(&data[l.offset + v * l.step()..]);
        let got: Vec<u32> =
            a[v * 12..v * 12 + 12].chunks(4).map(|c| u32::from_ne_bytes(c.try_into().unwrap())).collect();
        assert_eq!(got, want.map(f32::to_bits), "vertex {v}");
    }
}

fn as_floats(b: &[u8]) -> [f32; 3] {
    core::array::from_fn(|i| f32::from_ne_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

fn float3(size: usize, stride: usize, offset: usize) -> Layout {
    Layout { type_: GL_FLOAT, normalized: false, tsz: 4, size, stride, offset }
}

#[test]
fn float_tightly_packed() {
    check(float3(3, 0, 0), true, as_floats);
    check(float3(3, 12, 0), true, as_floats);
}

#[test]
fn float_strided() {
    check(float3(3, 24, 0), true, as_floats);
    check(float3(3, 13, 0), true, as_floats); /* an unaligned stride */
}

#[test]
fn float_interleaved() {
    check(float3(3, 32, 0), true, as_floats);
    check(float3(3, 32, 12), true, as_floats);
}

#[test]
fn float4_array_into_vec3_input_takes_the_first_three() {
    check(float3(4, 0, 0), true, as_floats);
    check(float3(4, 28, 4), true, as_floats);
}

#[test]
fn narrower_float_array_takes_the_slow_path() {
    check(float3(2, 0, 0), false, |b| {
        let f = as_floats(b);
        [f[0], f[1], 0.0]
    });
}

fn ubyte_n(stride: usize, offset: usize) -> Layout {
    Layout { type_: GL_UNSIGNED_BYTE, normalized: true, tsz: 1, size: 3, stride, offset }
}

fn short(stride: usize, offset: usize) -> Layout {
    Layout { type_: GL_SHORT, normalized: false, tsz: 2, size: 3, stride, offset }
}

#[test]
fn normalized_ubyte_is_converted() {
    let e = |b: &[u8]| core::array::from_fn(|i| b[i] as f32 / 255.0);
    check(ubyte_n(0, 0), false, e);
    check(ubyte_n(4, 0), false, e);
    check(ubyte_n(16, 4), false, e);
}

#[test]
fn short_is_converted() {
    let e = |b: &[u8]| core::array::from_fn(|i| i16::from_ne_bytes([b[i * 2], b[i * 2 + 1]]) as f32);
    check(short(0, 0), false, e);
    check(short(8, 0), false, e);
    check(short(20, 2), false, e);
}

/// Client memory changes after the draw: the arena keeps the old bytes.
#[test]
fn the_arena_keeps_its_copy() {
    let _g = context();
    let l = float3(3, 0, 0);
    let mut data = float_pattern(l.bytes() + 16);
    let (a, took) = arena(l, &data, true);
    assert!(took);
    data.fill(0);
    assert_eq!(a, float_pattern(l.bytes() + 16)[..VERTS * 12]);
}

/// Prints the time of a draw (the copy and the rest of the GL call) with the
/// fast path on and off, strided and tight. Not asserted.
#[test]
fn timing() {
    let _g = context();
    const N: u32 = 3000;
    for l in [float3(3, 0, 0), float3(3, 32, 0)] {
        let data = float_pattern(l.bytes() + 16);
        for (name, fast) in [("fast", true), ("slow", false), ("fast", true), ("slow", false)] {
            let t = std::time::Instant::now();
            for _ in 0..N {
                arena(l, &data, fast);
            }
            println!(
                "client array {} vertices, stride {}: {name} path {:.2} us a draw",
                VERTS,
                l.step(),
                t.elapsed().as_secs_f64() * 1e6 / N as f64
            );
        }
    }
}

/* ---- where the staging lives --------------------------------------------------- */

static FOUR: OnceLock<GLuint> = OnceLock::new();

const SIZES: [usize; 4] = [3, 2, 1, 4];

/// One indexed draw of four client arrays of 3, 2, 1 and 4 floats (every
/// width the back end interleaves) and client u16 indices. Returns the arrays
/// interleaved, the indices, and what the back end was handed (the four
/// arrays, then the indices).
fn draw_four(seed: usize, verts: usize) -> (Vec<u8>, Vec<u8>, Vec<Staged>) {
    const VS4: &str = "attribute vec3 a;\nattribute vec2 b;\nattribute float c;\nattribute vec4 d;\n\
        void main() { gl_Position = vec4(a, 1.0) + vec4(b, c, 0.0) + d; }\n";
    let prog = *FOUR.get_or_init(|| link(VS4, &[c"a", c"b", c"c", c"d"]));
    let row = SIZES.iter().sum::<usize>();
    let data: Vec<f32> = (0..verts * row).map(|i| (i + seed) as f32 * 0.37 - 5.0).collect();
    /* the last vertex is named, so every vertex is staged */
    let indices: Vec<u16> = (0..verts as u16 - 1).rev().chain([verts as u16 - 1; 3]).collect();
    let indices = &indices[indices.len() % 3..];
    // SAFETY: plain GL calls; the arrays outlive the draw.
    unsafe {
        glUseProgram(prog);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        let mut at = 0;
        for (i, n) in SIZES.into_iter().enumerate() {
            let p = data.as_ptr().add(at) as *const c_void;
            glVertexAttribPointer(i as GLuint, n as GLint, GL_FLOAT, GL_FALSE_B, row as GLsizei * 4, p);
            glEnableVertexAttribArray(i as GLuint);
            at += n;
        }
        glDrawElements(GL_TRIANGLES, indices.len() as GLsizei, GL_UNSIGNED_SHORT, indices.as_ptr() as *const c_void);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        for i in 0..SIZES.len() {
            glDisableVertexAttribArray(i as GLuint);
        }
    }
    let top = *indices.iter().max().unwrap() as usize + 1;
    let staged = STAGED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(staged.len(), 5, "four arrays and the indices");
    let bytes = data[..top * row].iter().flat_map(|f| f.to_ne_bytes()).collect();
    (bytes, indices.iter().flat_map(|i| i.to_ne_bytes()).collect(), staged)
}

/// What was handed over holds the application's values, wherever it lies.
fn check_staged(interleaved: &[u8], indices: &[u8], staged: &[Staged]) {
    let row = SIZES.iter().sum::<usize>() * 4;
    let mut at = 0;
    for (n, s) in SIZES.into_iter().zip(staged) {
        let want: Vec<u8> = interleaved.chunks_exact(row).flat_map(|v| &v[at..at + n * 4]).copied().collect();
        assert_eq!(s.bytes, want, "the staged rows of the {n}-float array");
        at += n * 4;
    }
    assert_eq!(staged[4].bytes, indices, "the staged indices");
}

/// No GPU memory, no device address.
fn check_on_heap(staged: &[Staged]) {
    for (i, s) in staged.iter().enumerate() {
        assert!(
            s.cpu != 0 && !in_gpu_memory(s.cpu),
            "block {i} is staged in GPU memory, which the back end reads back"
        );
        assert_eq!(s.gpu, 0, "block {i}: heap memory has no device address");
    }
}

/// The Vivante back end copies what the GL core stages, so the staging is
/// heap memory; the streams and the index list the GPU fetches still hold the
/// application's bytes, the four arrays interleaved in one stream.
#[cfg(feature = "gpu-vivante")]
#[test]
fn vivante_staging_is_outside_gpu_memory_and_the_gpu_fetches_the_same_bytes() {
    use yakogl::vivante::regs::*;
    let _g = context();
    let (interleaved, indices, staged) = draw_four(0, VERTS);
    let reg = |r: u32| REGS.lock().unwrap_or_else(|e| e.into_inner())[&r];
    assert_eq!(reg(nfe_vertex_streams_control(0)), vertex_stream_stride(40), "one stream of all four arrays");
    let vertices = gpu_bytes(u64::from(reg(nfe_vertex_streams_base_addr(0))), interleaved.len());
    assert!(vertices == interleaved, "the stream is not the application's interleaved array");
    assert_eq!(gpu_bytes(u64::from(reg(GC_FE_INDEX_STREAM_BASE_ADDR)), indices.len()), indices);
    check_staged(&interleaved, &indices, &staged);
    check_on_heap(&staged);
}

/// Draws after the first take no memory: no `gpu_alloc`, the same heap blocks.
#[cfg(feature = "gpu-vivante")]
#[test]
fn staging_takes_no_memory_after_the_first_draw() {
    let _g = context();
    for i in 0..4 {
        draw_four(i, VERTS); /* the back end's frames, too */
    }
    let before: Vec<usize> = draw_four(4, VERTS).2.iter().map(|s| s.cpu).collect();
    let (gpu, heap) = (blocks().len(), yakogl::util::heap_thread_net());
    for i in 5..25 {
        let now: Vec<usize> = draw_four(i, VERTS).2.iter().map(|s| s.cpu).collect();
        assert_eq!(now, before, "a staging block moved");
    }
    assert_eq!(blocks().len(), gpu, "a warm draw allocated GPU memory");
    assert_eq!(yakogl::util::heap_thread_net(), heap, "a warm draw kept heap memory");
}

/// A back end whose GPU reads the staging block itself (no capability bit)
/// gets GPU memory whose device address names the staged bytes; one that
/// copies gets heap memory; and the blocks follow a change between the two
/// (a GPU block that is large enough is kept, so each draw is larger).
#[cfg(not(feature = "gpu-vivante"))]
#[test]
fn the_capability_decides_where_the_staging_lives() {
    let _g = context();
    let set = |t: &'static YakoglBackend| {
        // SAFETY: a static table; the context's lock serialises the draws.
        unsafe { yakogl::backend::g_backend = t }
    };
    for round in 0..2 {
        let (v, i, staged) = draw_four(round, VERTS * (2 * round + 2));
        check_staged(&v, &i, &staged);
        for s in &staged {
            assert!(in_gpu_memory(s.cpu), "the GPU reads this block");
            assert_eq!(gpu_bytes(s.gpu, s.bytes.len()), s.bytes, "at its device address");
        }
        set(&table::COPYING);
        let (v, i, staged) = draw_four(round + 7, VERTS * (2 * round + 3));
        set(&table::BACKEND);
        check_staged(&v, &i, &staged);
        check_on_heap(&staged);
    }
}
