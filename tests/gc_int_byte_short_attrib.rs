// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP / X2): glVertexAttribIPointer arrays of GL_BYTE, GL_SHORT
//! (feeding an `ivec4` input, negative values included) and GL_UNSIGNED_BYTE,
//! GL_UNSIGNED_SHORT (feeding a `uvec4` input, values above 127 and 32767
//! included) sit in buffer objects and reach the shader as the exact integers,
//! not float bits (family gc-draw-int-byte-short-attrib, issue #24).
//!
//! The back end must program the pure-integer fetch (CONFIG0 TYPE BYTE_I or
//! SHORT_I, NORMALIZE SIGN_EXTEND for signed and OFF for unsigned, scale the
//! integer 1). The test reads the emitted vertex-element words and fetches
//! every vertex from the stream base and stride they name, in place in the
//! buffer, and compares the integers with the source values. Same harness as
//! tests/es3_int_attrib_gc.rs (the real GL core and Vivante back end over a
//! stand-in OSAL that keeps every submitted stream).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_int_byte_short_attrib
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
use yakogl::gl::draw::glDrawArrays;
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

fn vs(t: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) in highp vec4 p;\nlayout(location = 1) in highp {t}vec4 q;\n\
         layout(location = 2) in highp {t}vec4 r;\nflat out highp ivec4 v;\n\
         void main() {{ v = ivec4(q) + ivec4(r); gl_Position = p; }}\n"
    )
}
const FS: &str = "#version 300 es\nprecision mediump float;\nflat in highp ivec4 v;\nout vec4 o;\n\
                  void main() { o = vec4(v); }\n";

static POS: [f32; 12] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0];

/// What one draw programmed for elements 0..3: CONFIG0, SCALE, and the
/// stream's base address and control word.
#[derive(Clone, Copy, Debug)]
struct Elem {
    cfg0: u32,
    scale: u32,
    base: u32,
    control: u32,
}

/// The vertex-element and stream words in force at each DRAW_INSTANCED.
fn draws(kicks: &[Vec<u32>]) -> Vec<[Elem; 3]> {
    let none = Elem { cfg0: u32::MAX, scale: u32::MAX, base: u32::MAX, control: u32::MAX };
    let mut cur = [none; 3];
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
                    out.push(cur);
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    out
}

/// The integer one component of a pure-integer element reaches the shader
/// as, per the CONFIG0 fields (Mesa's meaning of BYTE_I / SHORT_I with
/// NORMALIZE SIGN_EXTEND or OFF): `None` for a type that is not one of them.
fn fetch_integer(cfg0: u32, src: &[u8]) -> Option<u32> {
    let sign = cfg0 & (0x3 << 14) == attrib_normalize(GC_NORMALIZE_SIGN_EXTEND);
    match cfg0 & 0xf {
        GC_DATA_TYPE_BYTE_I if sign => Some(src[0] as i8 as i32 as u32),
        GC_DATA_TYPE_BYTE_I => Some(src[0] as u32),
        GC_DATA_TYPE_SHORT_I if sign => Some(i16::from_le_bytes([src[0], src[1]]) as i32 as u32),
        GC_DATA_TYPE_SHORT_I => Some(u16::from_le_bytes([src[0], src[1]]) as u32),
        _ => None,
    }
}

/// One integer array type: its GL enum, size in bytes, and the values of the
/// three vertices' four components (the type's extremes among them).
struct IntCase {
    name: &'static str,
    ty: GLenum,
    size: usize,
    vals: [[i64; 4]; 3],
    /// The CONFIG0 TYPE and NORMALIZE the fetch must carry.
    want_type: u32,
    want_norm: u32,
}

const CASES: [IntCase; 4] = [
    IntCase {
        name: "GL_BYTE",
        ty: GL_BYTE,
        size: 1,
        vals: [[-128, 127, -1, 0], [1, -2, 3, -4], [100, -100, 5, -77]],
        want_type: GC_DATA_TYPE_BYTE_I,
        want_norm: GC_NORMALIZE_SIGN_EXTEND,
    },
    IntCase {
        name: "GL_UNSIGNED_BYTE",
        ty: GL_UNSIGNED_BYTE,
        size: 1,
        vals: [[255, 0, 128, 1], [2, 254, 127, 3], [200, 17, 129, 255]],
        want_type: GC_DATA_TYPE_BYTE_I,
        want_norm: GC_NORMALIZE_OFF,
    },
    IntCase {
        name: "GL_SHORT",
        ty: GL_SHORT,
        size: 2,
        vals: [[-32768, 32767, -1, 0], [1, -2, 300, -400], [12345, -12345, 5, -32767]],
        want_type: GC_DATA_TYPE_SHORT_I,
        want_norm: GC_NORMALIZE_SIGN_EXTEND,
    },
    IntCase {
        name: "GL_UNSIGNED_SHORT",
        ty: GL_UNSIGNED_SHORT,
        size: 2,
        vals: [[65535, 0, 32768, 1], [2, 65534, 32767, 3], [40000, 17, 256, 65535]],
        want_type: GC_DATA_TYPE_SHORT_I,
        want_norm: GC_NORMALIZE_OFF,
    },
];

/// A buffer holding `pre` bytes of padding, then three elements of `vals`
/// in `size`-byte components, `stride` bytes apart.
fn pack(vals: &[[i64; 4]; 3], size: usize, pre: usize, stride: usize) -> Vec<u8> {
    let mut b = vec![0xa5u8; pre + 2 * stride + 4 * size];
    for (v, comps) in vals.iter().enumerate() {
        for (c, &x) in comps.iter().enumerate() {
            let at = pre + v * stride + c * size;
            b[at..at + size].copy_from_slice(&(x as u64).to_le_bytes()[..size]);
        }
    }
    b
}

/// A buffer object holding `bytes`.
unsafe fn buffer(bytes: &[u8]) -> GLuint {
    let mut b: GLuint = 0;
    // SAFETY: plain GL calls; `bytes` outlives glBufferData.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_ARRAY_BUFFER, b);
        glBufferData(GL_ARRAY_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    b
}

/// Draw one triangle with the float array at 0 and what `arrays` binds at 1
/// and 2; the words of the one hardware draw.
fn draw_once(vs: &str, arrays: impl FnOnce()) -> [Elem; 3] {
    // SAFETY: plain GL calls; POS is a static.
    unsafe {
        glUseProgram(program(vs, FS));
        glViewport(0, 0, 64, 64);
        let pos = buffer(core::slice::from_raw_parts(POS.as_ptr() as *const u8, core::mem::size_of_val(&POS)));
        glBindBuffer(GL_ARRAY_BUFFER, pos);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        for i in 0..3 {
            glEnableVertexAttribArray(i);
        }
    }
    arrays();
    no_error("the setup");
    let _ = take_kicks();
    let refused = yakogl::vivante::backend::gc_refused_draws();
    // SAFETY: plain GL calls on the bound arrays.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    no_error("glDrawArrays");
    assert_eq!(yakogl::vivante::backend::gc_refused_draws().wrapping_sub(refused), 0, "nothing refused");
    let d = draws(&take_kicks());
    assert_eq!(d.len(), 1, "one hardware draw");
    d[0]
}

#[test]
fn byte_short_ubyte_ushort_buffer_arrays_reach_int_and_uint_inputs_as_integers() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for k in &CASES {
        /* case 72's shape: the array starts 5 bytes into its buffer; the
         * stride leaves a gap after each element */
        let (pre, stride) = if k.size == 1 { (5, 7) } else { (6, 10) };
        let data = pack(&k.vals, k.size, pre, stride);
        let span_len = 2 * stride + 4 * k.size;
        /* the words, and the bytes each integer stream's base address
         * names (read while the buffers live) */
        let (e, spans) = with_backend(|| {
            let e = draw_once(&vs(if k.want_norm == GC_NORMALIZE_SIGN_EXTEND { "i" } else { "u" }), || {
                // SAFETY: plain GL calls; one buffer per input.
                unsafe {
                    for loc in [1, 2] {
                        buffer(&data);
                        glVertexAttribIPointer(loc, 4, k.ty, stride as GLsizei, pre as *const c_void);
                    }
                }
            });
            (e, [1, 2].map(|s| gpu_bytes(e[s].base as u64, span_len)))
        });
        assert_eq!(e[0].scale, 1.0f32.to_bits(), "{}: the float array keeps scale 1.0f", k.name);
        assert_eq!(e[0].cfg0 & 0xf, GC_DATA_TYPE_FLOAT, "{}: the float array", k.name);
        let input = if k.want_norm == GC_NORMALIZE_SIGN_EXTEND { "ivec4" } else { "uvec4" };
        for slot in [1usize, 2] {
            let el = e[slot];
            let what = format!("{} -> {input}", k.name);
            assert_eq!(el.cfg0 & 0xf, k.want_type, "{what}: CONFIG0 TYPE");
            assert_eq!(el.cfg0 & (0x3 << 14), attrib_normalize(k.want_norm), "{what}: CONFIG0 NORMALIZE");
            assert_eq!(el.cfg0 & (0x3 << 12), attrib_num(4), "{what}: four components");
            assert_eq!(el.scale, 1, "{what}: NFE_GENERIC_ATTRIB_SCALE is the integer 1, not 1.0f");
            assert_eq!(vertex_stream_stride(el.control), stride as u32, "{what}: the array's own stride");
            /* in place: the stream reads the application's bytes, which
             * the per-vertex fetch below widens to the source values */
            let span = &spans[slot - 1];
            assert_eq!(span[..], data[pre..pre + span.len()], "{what}: fetched where it lies, nothing converted");
            for (v, comps) in k.vals.iter().enumerate() {
                for (c, &x) in comps.iter().enumerate() {
                    let at = v * stride + c * k.size;
                    let got = fetch_integer(el.cfg0, &span[at..at + k.size]);
                    assert_eq!(got, Some(x as i32 as u32), "{what}: vertex {v} component {c}");
                }
            }
        }
    }
}
