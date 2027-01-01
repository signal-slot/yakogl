// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex inputs a draw fetches are the linked program's
//! (`GlProgram::vertex_inputs`, built once by the link and read by every
//! draw), through the public GL API on the host: what a relink, a failed
//! relink of the current program, a matrix attribute and a program binary
//! leave the next draw to fetch.
//!
//! Every array is disabled and generic attribute `i` holds the constant
//! `i + 1`, so a row the back end is handed names the generic attribute it
//! came from; the register it must be in is the one the draw's own vertex
//! shader lists for the input.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_vertex_inputs
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_vertex_inputs
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_vertex_inputs
//! ```
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one --- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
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

/// What the back end was handed for one draw.
#[derive(Clone, Debug, Default)]
struct Drawn {
    /// The draw's constants, by register: (generic attribute it holds the
    /// value of, components fetched).
    rows: BTreeMap<u8, (u8, u8)>,
    /// The first register of each input the draw's vertex shader lists.
    regs: BTreeMap<String, u8>,
}

static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let mut out = Drawn::default();
    for a in &d.attribs[..(d.num_attribs as usize).min(d.attribs.len())] {
        assert!(a.stride == 0 && a.cpu_bytes == 16 && !a.cpu.is_null(), "a disabled array's constant");
        let mut w = [0u8; 4];
        // SAFETY: `cpu` holds `cpu_bytes` bytes for the duration of the call.
        core::ptr::copy_nonoverlapping(a.cpu as *const u8, w.as_mut_ptr(), 4);
        let generic = f32::from_ne_bytes(w) as u8 - 1;
        assert!(out.rows.insert(a.vi_reg, (generic, a.components)).is_none(), "one row a register");
    }
    let vs = &*d.vs;
    for (i, a) in vs.attribs[..vs.num_attribs as usize].iter().enumerate() {
        let name = String::from_utf8(yakogl::shaderc::attrib_name(vs, i).to_vec()).unwrap();
        let reg = out.regs.entry(name).or_insert(a.vi_reg);
        *reg = (*reg).min(a.vi_reg);
    }
    DRAWS.lock().unwrap().push(out);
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gl-vertex-inputs".as_ptr() as *const c_char,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        while glGetError() != GL_NO_ERROR {}
    }
    DRAWS.lock().unwrap().clear();
    g
}

/* ---- programs --------------------------------------------------------------- */

const VS_TWO: &str = "attribute vec4 a; attribute vec2 b; void main() { gl_Position = a + b.xyxy; }";
const VS_MATRIX: &str =
    "attribute vec4 a; attribute mat3 m; attribute vec2 b; void main() { gl_Position = a + vec4(m * a.xyz, 1.0) + b.xyxy; }";
const FS: &str = "precision mediump float; void main() { gl_FragColor = vec4(1.0); }";
const FS_BAD: &str =
    "precision mediump float; varying vec4 never_written; void main() { gl_FragColor = never_written; }";

/// Where the tests bind `m` to move it. The PowerVR's record has a row per
/// column, and each follows the binding. The other compilers' records have
/// one row a matrix, and `attrib_app_index` moves its first column only, so
/// there `m` stays at the location [`VS_MATRIX`] gives it, and the
/// attributes beside it move.
const M_AT: u8 = if cfg!(feature = "gpu-powervr") { 4 } else { 1 };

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

fn bind(p: GLuint, binds: &[(&str, GLuint)]) {
    for (name, index) in binds {
        let name = CString::new(*name).unwrap();
        // SAFETY: a NUL-terminated name.
        unsafe { glBindAttribLocation(p, *index, name.as_ptr()) };
    }
}

/// Link and return GL_LINK_STATUS.
fn link(p: GLuint) -> bool {
    let mut ok: GLint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    }
    ok == 1
}

/// A linked, current program of `vs`, and its two shaders.
fn program(vs: &str, binds: &[(&str, GLuint)]) -> (GLuint, GLuint, GLuint) {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    let p = unsafe { glCreateProgram() };
    // SAFETY: as above.
    unsafe {
        glAttachShader(p, v);
        glAttachShader(p, f);
    }
    bind(p, binds);
    assert!(link(p));
    // SAFETY: as above.
    unsafe { glUseProgram(p) };
    (p, v, f)
}

fn replace(p: GLuint, old: GLuint, new: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glDetachShader(p, old);
        glAttachShader(p, new);
    }
}

/// Draw with the current program: the GL error, and what reached the back end.
fn draw() -> (GLenum, Vec<Drawn>) {
    DRAWS.lock().unwrap().clear();
    // SAFETY: plain GL calls.
    let e = unsafe {
        for i in 0..16 {
            glVertexAttrib4f(i, (i + 1) as f32, 0.0, 0.0, 1.0);
        }
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glFinish();
        e
    };
    (e, std::mem::take(&mut *DRAWS.lock().unwrap()))
}

/// The current program's draw fetches exactly the `want`ed inputs: (name,
/// generic attribute, columns, components of a column). A matrix's columns
/// follow each other: the PowerVR counts dwords, so they are a column's
/// components apart; the others count registers of four.
fn fetches(what: &str, want: &[(&str, u8, u8, u8)]) {
    let (e, drawn) = draw();
    assert_eq!((e, drawn.len()), (GL_NO_ERROR, 1), "{what}: one draw");
    let d = &drawn[0];
    let mut rows = BTreeMap::new();
    for &(name, generic, columns, components) in want {
        let apart = if cfg!(feature = "gpu-powervr") { components } else { 1 };
        for k in 0..columns {
            rows.insert(d.regs[name] + k * apart, (generic + k, components));
        }
    }
    assert_eq!(d.rows, rows, "{what}: register -> (generic attribute, components); inputs at {:?}", d.regs);
}

fn delete(p: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/* ---- the tests -------------------------------------------------------------- */

#[test]
fn a_binding_reaches_the_draws_at_the_next_link_only() {
    let _g = context();
    let (p, ..) = program(VS_TWO, &[("a", 0), ("b", 1)]);
    fetches("the first link", &[("a", 0, 1, 4), ("b", 1, 1, 2)]);
    bind(p, &[("a", 5), ("b", 3)]);
    fetches("bound, not linked", &[("a", 0, 1, 4), ("b", 1, 1, 2)]);
    assert!(link(p));
    fetches("relinked while current", &[("a", 5, 1, 4), ("b", 3, 1, 2)]);
    delete(p);
}

#[test]
fn a_relink_with_another_vertex_shader_replaces_the_inputs() {
    let _g = context();
    let (p, two, _) = program(VS_TWO, &[("a", 0), ("b", 7), ("m", M_AT.into())]);
    fetches("two inputs", &[("a", 0, 1, 4), ("b", 7, 1, 2)]);
    let matrix = shader(GL_VERTEX_SHADER, VS_MATRIX);
    replace(p, two, matrix);
    fetches("attached, not linked", &[("a", 0, 1, 4), ("b", 7, 1, 2)]);
    assert!(link(p));
    fetches("with the matrix", &[("a", 0, 1, 4), ("b", 7, 1, 2), ("m", M_AT, 3, 3)]);
    replace(p, matrix, two);
    assert!(link(p));
    fetches("without it again", &[("a", 0, 1, 4), ("b", 7, 1, 2)]);
    delete(p);
}

#[test]
fn a_matrix_attribute_is_one_input_a_column_at_its_bound_location() {
    let _g = context();
    let (p, ..) = program(VS_MATRIX, &[("a", 0), ("m", 1), ("b", 4)]);
    fetches("the first link", &[("a", 0, 1, 4), ("m", 1, 3, 3), ("b", 4, 1, 2)]);
    bind(p, &[("a", 9), ("m", M_AT.into()), ("b", 10)]);
    assert!(link(p));
    fetches("relinked", &[("a", 9, 1, 4), ("m", M_AT, 3, 3), ("b", 10, 1, 2)]);
    delete(p);
}

/// A failed relink leaves the current program without an executable in this
/// GL (`p.linked`): its draws are refused and none reaches the back end with
/// the inputs of the link before. The link that then succeeds is the current
/// executable at once (ES 3.0 2.12.3), with its own inputs.
#[test]
fn a_failed_relink_of_the_current_program_leaves_no_stale_inputs() {
    let _g = context();
    let (p, two, good) = program(VS_TWO, &[("a", 0), ("b", 1)]);
    fetches("the first link", &[("a", 0, 1, 4), ("b", 1, 1, 2)]);
    let bad = shader(GL_FRAGMENT_SHADER, FS_BAD);
    let matrix = shader(GL_VERTEX_SHADER, VS_MATRIX);
    replace(p, good, bad);
    bind(p, &[("a", 7), ("b", 9), ("m", M_AT.into())]);
    assert!(!link(p), "the fragment shader reads a varying nothing writes");
    let (e, drawn) = draw();
    assert_eq!((e, drawn.len()), (GL_INVALID_OPERATION, 0), "no executable, no draw");
    replace(p, bad, good);
    replace(p, two, matrix);
    assert!(link(p));
    fetches("linked again, still current", &[("a", 7, 1, 4), ("b", 9, 1, 2), ("m", M_AT, 3, 3)]);
    delete(p);
}

/// glProgramBinary links the program it loads: the draws fetch the saved
/// program's inputs, not those the program object had before.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_loaded_program_binary_brings_its_inputs() {
    use yakogl::gl::es3::{glGetProgramBinary, glProgramBinary};
    let _g = context();
    let (saved, ..) = program(VS_MATRIX, &[("a", 8), ("m", M_AT.into()), ("b", 9)]);
    let (mut len, mut format) = (0, 0);
    let mut bytes;
    // SAFETY: the buffer has the size GL_PROGRAM_BINARY_LENGTH names.
    unsafe {
        glGetProgramiv(saved, GL_PROGRAM_BINARY_LENGTH, &mut len);
        bytes = vec![0u8; len as usize];
        glGetProgramBinary(saved, len, &mut len, &mut format, bytes.as_mut_ptr() as *mut c_void);
    }
    let (p, ..) = program(VS_TWO, &[("a", 0), ("b", 1)]);
    fetches("before the load", &[("a", 0, 1, 4), ("b", 1, 1, 2)]);
    // SAFETY: `len` bytes of a program binary.
    unsafe { glProgramBinary(p, format, bytes.as_ptr() as *const c_void, len) };
    fetches("loaded", &[("a", 8, 1, 4), ("m", M_AT, 3, 3), ("b", 9, 1, 2)]);
    delete(p);
    delete(saved);
}
