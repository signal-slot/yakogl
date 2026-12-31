// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex arrays the GPU cannot fetch in place, and index lists the GL core
//! copies: both are converted in blocks (`convert_blocks`, `stage_indices` in
//! src/gl/draw.rs), and what the back end is handed equals a reference that
//! reads one component, or one index, at a time and converts it by the
//! formulas of ES 3.0 2.1.6 and 2.8.
//!
//! - Every type, size, normalisation, integer form and input width, with
//!   tight, unaligned, overlapping and wide strides, unaligned offsets, a
//!   first vertex, and counts on both sides of a block.
//! - u8, u16 and u32 indices at unaligned base offsets, on a back end that
//!   takes u16 indices only and on one that takes u32; an index above 0xffff
//!   refuses the draw on the first.
//! - Each from a client array, a buffer the CPU sees and a buffer it reads
//!   through the OSAL (`gpu_read`, `gpu_write`). The array always ends with its
//!   last vertex: a client array lies against pages that fault, and the OSAL's
//!   copies check their range, so a block that reads past the end fails here.
//!
//! The back end is a stand-in that records what it is handed.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_vertex_convert
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_vertex_convert
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2"), target_os = "linux"))]

use core::ffi::{c_char, c_int, c_long, c_void};
use core::ptr::{null, null_mut};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::{self, GlesDraw, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- memory --------------------------------------------------------------- */

/// Does new GPU memory have a CPU view?
static MAPPED: AtomicBool = AtomicBool::new(true);

/// GPU memory: the device address is the host address, `impl_` the block.
unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let block = Box::into_raw(Box::new(vec![0u128; size.div_ceil(16)]));
    // SAFETY: the block was just made; `out` is a valid out-parameter.
    unsafe {
        let p = (*block).as_mut_ptr() as *mut c_void;
        let cpu = if MAPPED.load(Ordering::Relaxed) { p } else { null_mut() };
        *out = OsalGpuMem { cpu, gpu: p as u64, phys: p as u64, size, impl_: block as *mut c_void };
    }
    0
}

/// The stand-in GPU reads at the draw: a block is free at once.
unsafe extern "C" fn m_gpu_free(m: *mut OsalGpuMem) -> i32 {
    // SAFETY: `impl_` is the Box `m_gpu_alloc` made, freed once.
    drop(unsafe { Box::from_raw((*m).impl_ as *mut Vec<u128>) });
    0
}

unsafe extern "C" fn m_write(m: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: a live block, the range checked; `src` holds `n` bytes.
    unsafe {
        assert!(off + n <= (*m).size, "a write of {n} bytes at {off} past {}", (*m).size);
        core::ptr::copy_nonoverlapping(src as *const u8, ((*m).gpu as *mut u8).add(off), n);
    }
    0
}

unsafe extern "C" fn m_read(m: *mut OsalGpuMem, off: usize, dst: *mut c_void, n: usize) -> i32 {
    // SAFETY: as in `m_write`.
    unsafe {
        assert!(off + n <= (*m).size, "a read of {n} bytes at {off} past {}", (*m).size);
        core::ptr::copy_nonoverlapping(((*m).gpu as *const u8).add(off), dst as *mut u8, n);
    }
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: Some(m_write),
    gpu_read: Some(m_read),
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

extern "C" {
    fn mmap(at: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: c_long) -> *mut c_void;
    fn mprotect(at: *mut c_void, len: usize, prot: c_int) -> c_int;
}

/// Application memory between two ranges of pages that fault.
struct Guarded {
    start: *mut u8,
    len: usize,
}

impl Guarded {
    const PAGE: usize = 1 << 16; /* a multiple of every page size */

    fn new(len: usize) -> Guarded {
        let len = len.next_multiple_of(Self::PAGE);
        // SAFETY: a fresh private anonymous mapping, never unmapped.
        let start = unsafe {
            let p = mmap(null_mut(), len + 2 * Self::PAGE, 0, 0x22, -1, 0) as *mut u8;
            assert_ne!(p as isize, -1, "mmap");
            assert_eq!(mprotect(p.add(Self::PAGE) as *mut c_void, len, 3), 0, "mprotect");
            p.add(Self::PAGE)
        };
        Guarded { start, len }
    }

    /// `bytes` with the last one right before the pages that fault.
    fn at_end(&self, bytes: &[u8]) -> *const u8 {
        assert!(bytes.len() <= self.len);
        // SAFETY: inside the mapping's accessible part.
        unsafe {
            let p = self.start.add(self.len - bytes.len());
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            p
        }
    }
}

/* ---- the back end: what it is handed ---------------------------------------- */

#[derive(Default)]
struct Got {
    /// Attribute 0, when the core converted it.
    rows: Option<Vec<u32>>,
    index_size: u8,
    indices: Vec<u32>,
}

static GOT: Mutex<Option<Got>> = Mutex::new(None);

fn take_got() -> Option<Got> {
    GOT.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// `n` bytes the core staged: through the CPU view, or where the GPU reads.
///
/// # Safety
/// One of them holds `n` bytes.
unsafe fn staged(cpu: *const c_void, gpu: u64, n: usize) -> Vec<u8> {
    let p = if cpu.is_null() { gpu as *const u8 } else { cpu as *const u8 };
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts(p, n) }.to_vec()
}

/// The vertices a draw covers: the test's, as the draw does not say.
static VERTICES: Mutex<usize> = Mutex::new(0);

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a valid draw, its addresses this test's memory.
    let got = unsafe {
        let d = &*d;
        let a = &d.attribs[0];
        assert_eq!(d.num_attribs, 1);
        /* a buffer fetched in place names its data store */
        let rows = (a.buffer_bytes == 0).then(|| {
            assert_eq!((a.stride, a.offset), (u32::from(a.components) * 4, 0));
            let n = *VERTICES.lock().unwrap() * a.stride as usize;
            assert!(a.cpu.is_null() || a.cpu_bytes as usize == n, "{} bytes, not {n}", a.cpu_bytes);
            let b = staged(a.cpu, a.buffer_gpu, n);
            b.as_chunks::<4>().0.iter().map(|w| u32::from_ne_bytes(*w)).collect()
        });
        let isz = usize::from(d.index_size.max(2));
        let bytes = if d.index_buf_gpu == 0 && d.index_cpu.is_null() {
            Vec::new()
        } else {
            staged(d.index_cpu, d.index_buf_gpu, d.index_count as usize * isz)
        };
        let indices = bytes
            .chunks_exact(isz)
            .map(|s| {
                if isz == 2 {
                    u16::from_ne_bytes([s[0], s[1]]).into()
                } else {
                    u32::from_ne_bytes([s[0], s[1], s[2], s[3]])
                }
            })
            .collect();
        Got { rows, index_size: d.index_size, indices }
    };
    *GOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
    0
}

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: u32) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_kick_id() -> u32 {
    1
}
unsafe extern "C" fn b_kick_pending(_id: u32) -> bool {
    false
}

/// Fetches float32 only and takes u16 indices.
static U16_INDICES: YakoglBackend = YakoglBackend {
    name: c"gl-vertex-convert".as_ptr(),
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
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
};
/// Takes u32 indices as well.
static U32_INDICES: YakoglBackend = YakoglBackend { max_index_size: 4, ..U16_INDICES };

/* ---- the application -------------------------------------------------------- */

/// The one context, for one test at a time.
fn context() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    static ONCE: Once = Once::new();
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: static tables; the lock serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &U16_INDICES;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    CLIENT_COPY_FAST.store(false, Ordering::Relaxed); /* floats go through the blocks too */
    // SAFETY: plain GL calls.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glEnableVertexAttribArray(0);
    }
    g
}

/// A program whose one input is `ty`, made a vec4 by `wide`.
fn program(ty: &str, wide: &str) -> GLuint {
    let vs =
        format!("#version 300 es\nin highp {ty} a;\nvoid main() {{ gl_Position = {wide}; gl_PointSize = 1.0; }}\n");
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    // SAFETY: plain GL calls; one NUL-terminated source each.
    unsafe {
        let p = glCreateProgram();
        for (kind, text) in [(GL_VERTEX_SHADER, vs.as_str()), (GL_FRAGMENT_SHADER, fs)] {
            let s = glCreateShader(kind);
            let c = CString::new(text).unwrap();
            let src: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, src.as_ptr(), null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        let mut ok = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link: {vs}");
        p
    }
}

/// Where an array lies.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Home {
    Client,
    Buffer,
    /// A buffer, and the core's scratch, without a CPU view.
    Unmapped,
}

/// A buffer object of exactly `bytes`, or the client copy of them, bound to
/// `target`: the pointer that names byte `offset` of it.
fn place(home: Home, target: GLenum, name: GLuint, client: &Guarded, bytes: &[u8], offset: usize) -> *const c_void {
    // SAFETY: plain GL calls; `bytes` is live for the copy.
    unsafe {
        if home == Home::Client {
            glBindBuffer(target, 0);
            return client.at_end(bytes).add(offset) as *const c_void;
        }
        glBindBuffer(target, name);
        glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        offset as *const c_void
    }
}

fn buffer() -> GLuint {
    let mut b = 0;
    // SAFETY: room for one name.
    unsafe { glGenBuffers(1, &mut b) };
    b
}

/// xorshift: every byte value, no pattern a wrong stride could hide in.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x >> 24) as u8
    };
    (0..n).map(|_| next()).collect()
}

/* ---- the reference ------------------------------------------------------------ */

/// `c / (2^bits - 1)`, or the signed form; ES 3.0 2.1.6.
fn norm(v: f64, bits: u32, signed: bool) -> u32 {
    let max = ((1u64 << (bits - u32::from(signed))) - 1) as f64;
    ((v / max).max(-1.0) as f32).to_bits()
}

fn half(h: u16) -> u32 {
    let (sign, e, m) = (u32::from(h >> 15) << 31, i32::from(h >> 10 & 31), u32::from(h & 1023));
    let magnitude = match e {
        31 => return sign | 0x7f80_0000 | m << 13, /* infinity, or a NaN with its payload */
        0 => f64::from(m) * 2f64.powi(-24),
        _ => (1.0 + f64::from(m) / 1024.0) * 2f64.powi(e - 15),
    };
    sign | (magnitude as f32).to_bits()
}

/// Component `c` of the element that starts at `at`, one byte at a time.
fn component(data: &[u8], at: usize, c: usize, type_: GLenum, normalized: bool, integer: bool) -> u32 {
    let sz = type_size(type_);
    let raw = (0..sz).fold(0u32, |v, i| v | u32::from(data[at + c * sz + i]) << (8 * i));
    let bits = 8 * sz as u32;
    let signed = matches!(type_, GL_BYTE | GL_SHORT | GL_INT);
    let value = if signed { i64::from((raw << (32 - bits)) as i32 >> (32 - bits)) } else { i64::from(raw) };
    match type_ {
        GL_FLOAT => raw,
        GL_HALF_FLOAT => half(raw as u16),
        GL_FIXED => (f64::from(raw as i32) as f32 / 65536.0).to_bits(),
        _ if integer => value as u32,
        _ if normalized => norm(value as f64, bits, signed),
        _ => (value as f32).to_bits(),
    }
}

/// Field `c` of a packed word.
fn field(data: &[u8], at: usize, c: usize, signed: bool, normalized: bool) -> u32 {
    let word = u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let bits = if c == 3 { 2 } else { 10 };
    let raw = word >> (10 * c) & ((1 << bits) - 1);
    let v = if signed && raw >> (bits - 1) == 1 { raw as i32 - (1 << bits) } else { raw as i32 };
    if normalized {
        norm(v.into(), bits, signed)
    } else {
        (v as f32).to_bits()
    }
}

fn type_size(type_: GLenum) -> usize {
    match type_ {
        GL_BYTE | GL_UNSIGNED_BYTE => 1,
        GL_SHORT | GL_UNSIGNED_SHORT | GL_HALF_FLOAT => 2,
        _ => 4,
    }
}

/* ---- the arrays ----------------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
struct Format {
    type_: GLenum,
    size: usize,
    normalized: bool,
    integer: bool,
}

impl Format {
    fn packed(&self) -> bool {
        matches!(self.type_, GL_INT_2_10_10_10_REV | GL_UNSIGNED_INT_2_10_10_10_REV)
    }
    fn elem(&self) -> usize {
        if self.packed() {
            4
        } else {
            self.size * type_size(self.type_)
        }
    }
    /// The row of an input of `width` components.
    fn row(&self, data: &[u8], at: usize, width: usize) -> Vec<u32> {
        (0..width)
            .map(|c| match c {
                _ if self.packed() => field(data, at, c, self.type_ == GL_INT_2_10_10_10_REV, self.normalized),
                _ if c < self.size => component(data, at, c, self.type_, self.normalized, self.integer),
                3 if self.integer => 1,
                3 => 1f32.to_bits(),
                _ => 0,
            })
            .collect()
    }
}

/// Every format of glVertexAttribPointer (`integer` false) or
/// glVertexAttribIPointer.
fn formats(integer: bool) -> Vec<Format> {
    let ints = [GL_BYTE, GL_UNSIGNED_BYTE, GL_SHORT, GL_UNSIGNED_SHORT, GL_INT, GL_UNSIGNED_INT];
    let mut all = Vec::new();
    for type_ in ints.into_iter().chain([GL_FLOAT, GL_FIXED, GL_HALF_FLOAT]).take(if integer { 6 } else { 9 }) {
        for size in 1..=4 {
            all.push(Format { type_, size, normalized: false, integer });
            if !integer {
                all.push(Format { type_, size, normalized: true, integer });
            }
        }
    }
    if !integer {
        for type_ in [GL_INT_2_10_10_10_REV, GL_UNSIGNED_INT_2_10_10_10_REV] {
            all.extend([false, true].map(|normalized| Format { type_, size: 4, normalized, integer }));
        }
    }
    all
}

/// Draws each format from `home` in every layout and compares the rows; at
/// least one array must have been converted for each.
fn check_arrays(home: Home, integer: bool) {
    let _g = context();
    let programs: Vec<GLuint> = match integer {
        true => [("int", "vec4(a)"), ("ivec2", "vec4(a, a)"), ("ivec3", "vec4(a, 1)"), ("ivec4", "vec4(a)")],
        false => [("float", "vec4(a)"), ("vec2", "vec4(a, a)"), ("vec3", "vec4(a, 1.0)"), ("vec4", "a")],
    }
    .iter()
    .map(|(ty, wide)| program(ty, wide))
    .collect();
    let bytes = noise(64 << 10);
    let client = Guarded::new(bytes.len());
    let name = buffer();
    MAPPED.store(home != Home::Unmapped, Ordering::Relaxed);
    for f in formats(integer) {
        let elem = f.elem();
        /* 0 tight; below the element, overlapping; around it, unaligned; up
         * to and past the stride whose gaps a block reads along */
        for stride in [0, 1, elem - 1, elem, elem + 1, elem + 2, elem + 4, 24, 36, 63, 64, 65, 100, 255] {
            let step = if stride == 0 { elem } else { stride };
            let mut converted = 0;
            for (width, (offset, (first, count))) in (1..=4).flat_map(|w| {
                /* blocks of 32, or fewer at the wider strides */
                let runs = [(0, 1), (3, 32), (1, 33), (0, 70)];
                [0, 1, 2, 3].into_iter().zip(runs).map(move |r| (w, r))
            }) {
                let last = offset + (first + count - 1) * step + elem;
                let data = &bytes[width * 7..][..last]; /* ends with its last vertex */
                let what =
                    format!("{f:x?} into {width}, stride {stride}, offset {offset}, {first} + {count}, {home:?}");
                *VERTICES.lock().unwrap() = count;
                // SAFETY: plain GL calls; the array is live for the draw.
                unsafe {
                    glUseProgram(programs[width - 1]);
                    let p = place(home, GL_ARRAY_BUFFER, name, &client, data, offset);
                    let (size, stride) = (f.size as GLint, stride as GLsizei);
                    if integer {
                        glVertexAttribIPointer(0, size, f.type_, stride, p);
                    } else {
                        glVertexAttribPointer(0, size, f.type_, f.normalized.into(), stride, p);
                    }
                    glDrawArrays(GL_POINTS, first as GLint, count as GLsizei);
                    assert_eq!(glGetError(), GL_NO_ERROR, "{what}");
                }
                let Some(rows) = take_got().expect("the draw reached the back end").rows else {
                    continue; /* 32-bit words as wide as the input: fetched in place */
                };
                converted += 1;
                let want: Vec<u32> =
                    (first..first + count).flat_map(|v| f.row(data, offset + v * step, width)).collect();
                assert_eq!(rows.len(), want.len(), "{what}");
                if let Some(i) = (0..want.len()).find(|&i| rows[i] != want[i]) {
                    panic!("{what}: vertex {}, component {}: {:#x}, not {:#x}", i / width, i % width, rows[i], want[i]);
                }
            }
            let words = matches!(f.type_, GL_FLOAT) || (integer && type_size(f.type_) == 4);
            assert!(converted == 16 || (words && home != Home::Client), "{f:x?}: {converted} converted");
        }
    }
    MAPPED.store(true, Ordering::Relaxed);
}

#[test]
fn client_arrays() {
    check_arrays(Home::Client, false);
    check_arrays(Home::Client, true);
}

#[test]
fn buffer_arrays() {
    check_arrays(Home::Buffer, false);
    check_arrays(Home::Buffer, true);
}

#[test]
fn buffer_arrays_without_a_cpu_view() {
    check_arrays(Home::Unmapped, false);
    check_arrays(Home::Unmapped, true);
}

/* ---- the indices ----------------------------------------------------------------- */

/// Draws `list` as indices of `esz` bytes from byte `offset` of an array that
/// ends with them, with a ubyte array of exactly the vertices they name.
/// `None`: refused.
fn draw_indices(
    home: Home,
    names: [GLuint; 2],
    client: &Guarded,
    list: &[u32],
    esz: usize,
    offset: usize,
) -> Option<Got> {
    let mut bytes = noise(offset);
    bytes.extend(list.iter().flat_map(|v| v.to_le_bytes().into_iter().take(esz)));
    let vertices = *list.iter().max().unwrap() as usize + 1;
    *VERTICES.lock().unwrap() = vertices;
    // SAFETY: plain GL calls; the arrays are live for the draw.
    unsafe {
        let array = vec![7u8; vertices];
        glBindBuffer(GL_ARRAY_BUFFER, names[0]);
        glBufferData(GL_ARRAY_BUFFER, vertices as GLsizeiptr, array.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(0, 1, GL_UNSIGNED_BYTE, GL_FALSE_B, 0, null());
        let p = place(home, GL_ELEMENT_ARRAY_BUFFER, names[1], client, &bytes, offset);
        let type_ = [GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT, GL_UNSIGNED_INT][esz / 2];
        glDrawElements(GL_POINTS, list.len() as GLsizei, type_, p);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    take_got()
}

fn check_indices(home: Home) {
    let _g = context();
    let prog = program("vec4", "a");
    let names = [buffer(), buffer()];
    let client = Guarded::new(4096);
    let random: Vec<u32> = noise(4 * 400).as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(prog) };
    MAPPED.store(home != Home::Unmapped, Ordering::Relaxed);
    for table in [&U16_INDICES, &U32_INDICES] {
        // SAFETY: a static table; the context's lock serialises the draws.
        unsafe { backend::g_backend = table };
        let takes_u32 = table.max_index_size == 4;
        for esz in [1, 2, 4] {
            for (count, offset) in [(1, 0), (127, 1), (128, 2), (129, 3), (256, 4), (300, 6), (300, 0)] {
                /* the largest index first, inside, at a block's edges, last */
                for peak in [0, count / 2, 127, 128, count - 1] {
                    if peak >= count {
                        continue;
                    }
                    let top = [0xff, 0xffff, if takes_u32 { 0x1_0003 } else { 0xffff }][esz / 2];
                    let mut list: Vec<u32> = random[..count].iter().map(|r| r % top).collect();
                    list[peak] = top;
                    let what = format!("{count} indices of {esz} at {offset}, the largest at {peak}, {home:?}");
                    let got = draw_indices(home, names, &client, &list, esz, offset).expect(&what);
                    assert_eq!(got.index_size, if esz == 4 && takes_u32 { 4 } else { 2 }, "{what}");
                    assert!(got.indices == list, "{what}");
                    /* the range found is the one converted: b_draw checked its size */
                    assert_eq!(got.rows.expect("converted").len(), (top as usize + 1) * 4, "{what}");

                    if esz == 4 && !takes_u32 {
                        list[peak] = 0x1_0000;
                        let before = backend::draws_refused();
                        let got = draw_indices(home, names, &client, &list, esz, offset);
                        assert!(got.is_none(), "{what}: an index above 0xffff was drawn");
                        assert_eq!(backend::draws_refused(), before + 1, "{what}");
                    }
                }
            }
        }
    }
    // SAFETY: as above.
    unsafe { backend::g_backend = &U16_INDICES };
    MAPPED.store(true, Ordering::Relaxed);
}

#[test]
fn client_indices() {
    check_indices(Home::Client);
}

#[test]
fn buffer_indices() {
    check_indices(Home::Buffer);
}

#[test]
fn buffer_indices_without_a_cpu_view() {
    check_indices(Home::Unmapped);
}
