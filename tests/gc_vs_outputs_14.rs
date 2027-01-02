// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the vertex streams of a
//! draw whose vertex shader has ten or more inputs and outputs
//! (gc-vs-outputs-14). dEQP-GLES3.functional.transform_feedback.array.
//! interleaved.triangles.highp_mat3 hung the GPU: ten interleaved client
//! arrays, nine vec3 varyings and position. Every VS state word we emitted
//! for it was already Mesa etnaviv's (vs-outputs-14-cause); the one
//! difference left was the vertex streams. The GL core stages each client
//! array in a scratch of its own, and the back end gave each attribute its
//! own stream -- ten streams, where Mesa merges the interleaved arrays into
//! one binding (Mesa 26.2.1 src/mesa/main/arrayobj.c:673-740) and etnaviv
//! fetches its ten elements out of one stream (etnaviv_state.c:724-772).
//! src/vivante/backend.rs `build_vertex_input` now interleaves the staged
//! arrays again into one stream (docs/notes/imx8mp-draw-state.md, "Vertex
//! streams").
//!
//! The draw goes through the GL and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream and models the GPU's
//! register file (the last value written to each register). The test holds:
//!
//! - the highp_mat3 shape (ten inputs, ten outputs): one stream of stride
//!   124, the ten elements at START 0, 16, 28, .. 112 with END measured from
//!   the run's start (16 .. 124) and NONCONSECUTIVE on the last only, as
//!   etnaviv programs it; the stream's bytes are the application's own
//!   interleaved array;
//! - the VS words vs-outputs-14-cause found equal to Mesa's for it
//!   (VS_OUTPUT_COUNT 0xa, VS_INPUT_COUNT 0x10a, VS_TEMP_REGISTER_CONTROL
//!   0xa, VS_LOAD_BALANCING 0x0f3f030e, PA_VS_OUTPUT_COUNT 0xa) stay as they
//!   were; VS_HALTI5_OUTPUT_COUNT and VS_HALTI5_UNK008A0 are the built part's
//!   for ten outputs (src/vivante/shader.rs vs_window_words: Mesa's 0xa00a and
//!   0x01b1000e then; on the i.MX8MP field C of the second a quarter of it
//!   since, on the i.MX 8M Nano NXP's two words);
//! - the mat2x3 shape (seven inputs, seven outputs, which passes on the X2):
//!   its VS words are unchanged (VS_LOAD_BALANCING 0x0f3f0311 as etna_shc
//!   gives) and its seven elements are one stream of stride 88;
//! - staged arrays share a stream only with those of their divisor and row
//!   count, a run ends where the next element is in another stream, and a
//!   disabled array's constant keeps a stream of its own.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-imx8mn,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_vs_outputs_14
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online --test gc_vs_outputs_14
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawArraysInstanced};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::{glFinish, glGetError};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{
    glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribDivisor, glVertexAttribPointer,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, the register file modelled -------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The last value written to each register, over every stream.
    regs: BTreeMap<u32, u32>,
    draws: u32,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    /* leaked, not dropped: a static of the library may still name the block */
    with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every LOAD_STATE write of one stream into the register file; the draws.
fn walk(p: &mut Platform, words: &[u32]) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    p.regs.insert(base + 4 * k as u32, v);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                p.draws += 1;
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some((&base, a)) = p.allocs.range(..=k.stream_gpu).next_back() else { return -22 };
        let (at, n) = ((k.stream_gpu - base) as usize, k.stream_bytes as usize);
        if at + n > a.len() * 8 {
            return -22;
        }
        // SAFETY: the stand-in's own allocation, read as u32 words inside its size.
        let words = unsafe { core::slice::from_raw_parts((a.as_ptr() as *const u8).add(at) as *const u32, n / 4) };
        let words = words.to_vec();
        walk(p, &words);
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

/// `len` bytes of GPU memory at `gpu`, as the stand-in holds them.
fn gpu_bytes(gpu: u64, len: usize) -> Vec<u8> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("a live allocation holds the address");
        let at = (gpu - base) as usize;
        assert!(at + len <= a.len() * 8, "{len} bytes at {gpu:#x} run past the allocation");
        // SAFETY: the stand-in's own allocation, inside its size.
        unsafe { core::slice::from_raw_parts((a.as_ptr() as *const u8).add(at), len) }.to_vec()
    })
}

fn reg(r: u32) -> u32 {
    with_platform(|p| *p.regs.get(&r).unwrap_or_else(|| panic!("register {r:#x} was never written")))
}

/* ---- the GL ------------------------------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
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
        if ok != 1 {
            let mut log = [0 as c_char; 1024];
            glGetShaderInfoLog(s, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
            panic!("did not compile: {}\n{text:?}", text_of(&log));
        }
        s
    }
}

/// dEQP's BasicArrayCase shape for a matrix type of `cols` vec3 columns
/// (`mat3` 3, `mat2x3` 2): `v_varA[1]` and `v_varB[2]` smooth, passed through
/// from three matrix attributes, and gl_Position; the fragment shader reads
/// every column. Attribute locations: a_position 0, then the columns.
fn program(ty: &str, cols: usize) -> GLuint {
    let vs = format!(
        "#version 300 es\n\
         in highp vec4 a_position;\n\
         in highp {ty} a_varA;\nin highp {ty} a_varB0;\nin highp {ty} a_varB1;\n\
         out highp {ty} v_varA[1];\nout highp {ty} v_varB[2];\n\
         void main() {{\n    gl_Position = a_position;\n\
             v_varA[0] = a_varA;\n    v_varB[0] = a_varB0;\n    v_varB[1] = a_varB1;\n}}\n"
    );
    let mut sum = String::new();
    for c in 0..cols {
        sum += &format!("    s += v_varA[0][{c}] + v_varB[0][{c}] + v_varB[1][{c}];\n");
    }
    let fs = format!(
        "#version 300 es\nprecision highp float;\n\
         in highp {ty} v_varA[1];\nin highp {ty} v_varB[2];\n\
         layout(location = 0) out highp vec4 o;\n\
         void main() {{\n    highp vec3 s = vec3(0.0);\n{sum}    o = vec4(s, 1.0);\n}}\n"
    );
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_varA".as_ptr());
        let b0 = CString::new("a_varB0").unwrap();
        let b1 = CString::new("a_varB1").unwrap();
        glBindAttribLocation(p, 1 + cols as GLuint, b0.as_ptr());
        glBindAttribLocation(p, 1 + 2 * cols as GLuint, b1.as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            let mut log = [0 as c_char; 1024];
            glGetProgramInfoLog(p, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
            panic!("{ty}: does not link: {}", text_of(&log));
        }
        p
    }
}

/// The reproducer's draw: 41 triangles.
const VERTICES: usize = 123;

/// One interleaved vertex array, dEQP's layout: vec4 position, then `3 *
/// cols` vec3 columns, every float a different value.
fn vertex_data(cols: usize) -> (Vec<f32>, usize) {
    let floats = 4 + 9 * cols;
    let data = (0..VERTICES * floats).map(|k| (k % 977) as f32 / 977.0 - 0.5).collect();
    (data, floats * 4)
}

/// The vertex element words of the first `n` elements: (stream, START, END,
/// NONCONSECUTIVE).
fn elements(n: usize) -> Vec<(u32, u32, u32, bool)> {
    (0..n as u32)
        .map(|i| {
            let (c0, c1) = (reg(nfe_generic_attrib_config0(i)), reg(nfe_generic_attrib_config1(i)));
            ((c0 >> 8) & 0xf, (c0 >> 16) & 0xff, c1 & 0xff, c1 & GC_ATTRIB_NONCONSECUTIVE != 0)
        })
        .collect()
}

/// What etnaviv programs for elements of `sizes` bytes consecutive in one
/// stream: START each one's offset, END from the run's start (the stream's
/// start), NONCONSECUTIVE on the last.
fn one_run(sizes: &[u32]) -> Vec<(u32, u32, u32, bool)> {
    let mut off = 0;
    sizes
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let e = (0, off, off + s, i + 1 == sizes.len());
            off += s;
            e
        })
        .collect()
}

/// Draws the matrix case with its client array; returns the array.
fn draw_client(ty: &str, cols: usize) -> (Vec<f32>, usize) {
    let p = program(ty, cols);
    let (data, stride) = vertex_data(cols);
    let draws_before = with_platform(|p| p.draws);
    // SAFETY: `data` outlives the draw (glFinish below).
    unsafe {
        glUseProgram(p);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        let base = data.as_ptr() as *const u8;
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, stride as GLsizei, base as *const c_void);
        glEnableVertexAttribArray(0);
        for k in 0..3 * cols {
            let loc = 1 + k as GLuint;
            glVertexAttribPointer(loc, 3, GL_FLOAT, 0, stride as GLsizei, base.add(16 + 12 * k) as *const c_void);
            glEnableVertexAttribArray(loc);
        }
        glDrawArrays(GL_TRIANGLES, 0, VERTICES as GLsizei);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{ty}: the draw");
        for k in 0..=3 * cols {
            glDisableVertexAttribArray(k as GLuint);
        }
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert!(with_platform(|p| p.draws) > draws_before, "{ty}: no DRAW_INSTANCED reached the GPU");
    (data, stride)
}

/// The words vs-outputs-14-cause read for the highp_mat3 reproducer and
/// found equal to Mesa etnaviv's (etnaviv_shader.c, etnaviv_emit.c,
/// compiler_nir.c of Mesa 26.2.1); and mat2x3's load balancing, as etna_shc
/// gives it.
fn vs_words() -> [(u32, u32); 7] {
    [
        GC_VS_OUTPUT_COUNT,
        GC_VS_INPUT_COUNT,
        GC_VS_TEMP_REGISTER_CONTROL,
        GC_VS_LOAD_BALANCING,
        GC_VS_HALTI5_OUTPUT_COUNT,
        GC_VS_HALTI5_UNK008A0,
        GC_PA_VS_OUTPUT_COUNT,
    ]
    .map(|r| (r, reg(r)))
}

/// highp_mat3: ten interleaved client arrays are one stream of stride 124,
/// as Mesa fetches them, and the VS words are what they were.
#[test]
fn mat3_ten_inputs_one_stream_as_mesa() {
    let _g = context();
    let (data, stride) = draw_client("mat3", 3);
    assert_eq!(stride, 124);
    let mut sizes = vec![16];
    sizes.extend([12; 9]);
    assert_eq!(elements(10), one_run(&sizes), "mat3: the ten elements of one stream (etnaviv_state.c:724-772)");
    assert_eq!(reg(nfe_vertex_streams_control(0)), vertex_stream_stride(124), "mat3: the stream's stride");
    assert_eq!(reg(nfe_vertex_streams_vertex_divisor(0)), 0, "mat3: per vertex");
    /* the stream holds the application's interleaved array, byte for byte */
    let got = gpu_bytes(u64::from(reg(nfe_vertex_streams_base_addr(0))), VERTICES * stride);
    let want: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
    assert!(got == want, "mat3: the stream's bytes are not the application's array");

    let (output_count, unk008a0) =
        if cfg!(feature = "vivante-imx8mn") { (0x500a, 0x0030_8005) } else { (0xa00a, 0x0061_000e) };
    assert_eq!(
        vs_words(),
        [
            (GC_VS_OUTPUT_COUNT, 0x0a),
            (GC_VS_INPUT_COUNT, 0x10a),
            (GC_VS_TEMP_REGISTER_CONTROL, 0x0a),
            (GC_VS_LOAD_BALANCING, 0x0f3f_030e),
            (GC_VS_HALTI5_OUTPUT_COUNT, output_count),
            (GC_VS_HALTI5_UNK008A0, unk008a0),
            (GC_PA_VS_OUTPUT_COUNT, 0x0a),
        ],
        "mat3: the VS words for ten inputs and ten outputs (Mesa's, but the two window words: the built part's)"
    );
}

/// mat2x3: seven outputs (passes on the X2). The VS words are unchanged;
/// the seven arrays are one stream of stride 88.
#[test]
fn mat2x3_seven_outputs_unchanged() {
    let _g = context();
    let (data, stride) = draw_client("mat2x3", 2);
    assert_eq!(stride, 88);
    let mut sizes = vec![16];
    sizes.extend([12; 6]);
    assert_eq!(elements(7), one_run(&sizes), "mat2x3: the seven elements of one stream");
    assert_eq!(reg(nfe_vertex_streams_control(0)), vertex_stream_stride(88), "mat2x3: the stream's stride");
    let got = gpu_bytes(u64::from(reg(nfe_vertex_streams_base_addr(0))), VERTICES * stride);
    let want: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
    assert!(got == want, "mat2x3: the stream's bytes are not the application's array");

    let words = vs_words();
    assert_eq!(words[0], (GC_VS_OUTPUT_COUNT, 7), "mat2x3: position and six columns");
    assert_eq!(words[3], (GC_VS_LOAD_BALANCING, 0x0f3f_0311), "mat2x3: VS_LOAD_BALANCING as etna_shc gives it");
    assert_eq!(words[6], (GC_PA_VS_OUTPUT_COUNT, 7));
}

/// Staged arrays share a stream only with those of the same divisor and
/// row count, and a run of consecutive elements ends where the next element
/// is in another stream: client arrays at locations 0..=2 and 5 per vertex,
/// 3 and 4 per instance, 6 disabled (its constant). Buffer-object arrays
/// fetched in place keep a stream each, as before.
#[test]
fn staged_arrays_group_by_divisor_and_a_constant_keeps_its_own() {
    let _g = context();
    let p = program("mat2x3", 2);
    const INSTANCES: usize = 2;
    let pos: Vec<f32> = (0..VERTICES * 4).map(|k| (k % 61) as f32 / 61.0).collect();
    let col =
        |seed: usize, rows: usize| -> Vec<f32> { (0..rows * 3).map(|k| ((k + seed) % 89) as f32 / 89.0).collect() };
    let cols: Vec<Vec<f32>> =
        (0..5).map(|k| col(7 * k + 1, if k == 2 || k == 3 { INSTANCES } else { VERTICES })).collect();
    // SAFETY: the arrays outlive the draw (glFinish below).
    unsafe {
        glUseProgram(p);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        for (k, c) in cols.iter().enumerate() {
            let loc = 1 + k as GLuint;
            glVertexAttribPointer(loc, 3, GL_FLOAT, 0, 0, c.as_ptr() as *const c_void);
            glEnableVertexAttribArray(loc);
            glVertexAttribDivisor(loc, u32::from(k == 2 || k == 3));
        }
        glDisableVertexAttribArray(6);
        glDrawArraysInstanced(GL_TRIANGLES, 0, VERTICES as GLsizei, INSTANCES as GLsizei);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the instanced draw");
        for k in 0..7 {
            glVertexAttribDivisor(k, 0);
            glDisableVertexAttribArray(k);
        }
        glUseProgram(0);
        glDeleteProgram(p);
    }
    assert_eq!(
        elements(7),
        vec![
            (0, 0, 16, false),
            (0, 16, 28, false),
            (0, 28, 40, true),
            (1, 0, 12, false),
            (1, 12, 24, true),
            (0, 40, 12, true),
            (2, 0, 12, true),
        ],
        "per-vertex arrays in stream 0, per-instance in 1, the constant in 2"
    );
    assert_eq!(reg(nfe_vertex_streams_control(0)), vertex_stream_stride(52));
    assert_eq!(reg(nfe_vertex_streams_control(1)), vertex_stream_stride(24));
    assert_eq!(reg(nfe_vertex_streams_control(2)), vertex_stream_stride(0), "the constant: a zero stride");
    assert_eq!(
        [0, 1, 2].map(|s| reg(nfe_vertex_streams_vertex_divisor(s))),
        [0, 1, 0],
        "the divisor words of the three streams"
    );
    /* each stream's rows interleave its arrays' elements */
    let interleave = |parts: &[&[f32]], widths: &[usize], rows: usize| -> Vec<u8> {
        let mut out = Vec::new();
        for r in 0..rows {
            for (p, w) in parts.iter().zip(widths) {
                out.extend(p[r * w..(r + 1) * w].iter().flat_map(|f| f.to_le_bytes()));
            }
        }
        out
    };
    let want0 = interleave(&[&pos, &cols[0], &cols[1], &cols[4]], &[4, 3, 3, 3], VERTICES);
    let got0 = gpu_bytes(u64::from(reg(nfe_vertex_streams_base_addr(0))), want0.len());
    assert!(got0 == want0, "stream 0's bytes are not the per-vertex arrays interleaved");
    let want1 = interleave(&[&cols[2], &cols[3]], &[3, 3], INSTANCES);
    let got1 = gpu_bytes(u64::from(reg(nfe_vertex_streams_base_addr(1))), want1.len());
    assert_eq!(got1, want1, "stream 1's bytes are the per-instance arrays interleaved");
}
