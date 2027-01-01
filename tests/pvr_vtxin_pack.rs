// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: vertex attributes are packed into the vertex-input registers by
//! their components, as Mesa packs them (docs/notes/pvr-terrain-heavy-kick.md,
//! fix 12; issue #1199).
//!
//! Each placed attribute location takes as many registers as its attribute is
//! declared wide (`powervr::abi::attribs_placed`, `vtxin_reg`), where every
//! location took four. So nothing may write more dwords than that for a
//! location: the register after it is the next attribute's.
//!
//! The draws go through the public GL API on the host to a stand-in back end
//! that keeps what `src/pvr/backend.rs` makes a DMA of (`GlesAttrib`: first
//! register `vi_reg`, `components` dwords). For each draw:
//!
//! - the DMAs' destinations are the record's registers, and no two DMAs, nor
//!   a DMA and an id register, share one (each register is written once, so
//!   the order of the DMAs cannot matter);
//! - the shader, run on the USC byte model (tests/usc_exec) with exactly
//!   those registers filled and a sentinel in every other, gives the values
//!   GL defines. Each output is one attribute component times 1 plus nothing
//!   else, so a register read from the wrong place shows.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vtxin_pack
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

mod usc_exec;

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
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
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::ShcShader;

/// Vertices of every draw.
const VERTS: usize = 3;

/* ---- a context on the host ------------------------------------------------ */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* a page at least, as the Zephyr OSAL rounds */
    let mem = Box::leak(vec![0u8; size.next_multiple_of(4096)].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out =
        OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size: mem.len(), impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// One draw: its vertex shader and, for each attribute, the first register
/// the fetch writes and the dwords it moves at each vertex.
struct Drawn {
    vs: ShcShader,
    dmas: Vec<(u8, Vec<Vec<u32>>)>,
}

// SAFETY: the shader's pointers are into the compiler's keep region; the
// tests that read them are serialised by `context`.
unsafe impl Send for Drawn {}

static DRAWS: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the draw, its vertex shader and its arrays are valid for the
    // call; on the host a buffer's GPU address is its CPU address
    // (`m_gpu_alloc`), and the GL core checked the elements' extent.
    let d = &*d;
    let dmas = d.attribs[..d.num_attribs as usize]
        .iter()
        .map(|a| {
            let base =
                if a.cpu.is_null() { (a.buffer_gpu + u64::from(a.offset)) as *const u8 } else { a.cpu as *const u8 };
            /* stride 0: a constant, the same element at every vertex */
            let word =
                |v: usize, c: usize| core::ptr::read_unaligned(base.add(v * a.stride as usize + c * 4) as *const u32);
            (a.vi_reg, (0..VERTS).map(|v| (0..a.components as usize).map(|c| word(v, c)).collect()).collect())
        })
        .collect();
    DRAWS.lock().unwrap().push(Drawn { vs: *d.vs, dmas });
    0
}

static OSAL: OsalOps = {
    // SAFETY: OsalOps is Options of fn pointers; all-zero is None.
    let mut o: OsalOps = unsafe { core::mem::zeroed() };
    o.gpu_alloc = Some(m_gpu_alloc);
    o.gpu_free = Some(m_gpu_free);
    o.cache_flush = Some(m_cache);
    o.cache_invd = Some(m_cache);
    o
};

const fn backend(formats: u32) -> YakoglBackend {
    // SAFETY: a pointer, Options of fn pointers, bools and integers: all-zero
    // is null, None, false, 0 (a field another change adds needs no edit).
    let mut b: YakoglBackend = unsafe { core::mem::zeroed() };
    b.name = c"pvr-vtxin-pack".as_ptr() as *const c_char;
    b.native_attrib_formats = formats;
    b.init = Some(b_ok);
    b.draw = Some(b_draw);
    b.flush = Some(b_ok);
    b.finish = Some(b_ok);
    b.heap_base = Some(b_heap_base);
    b.max_instance_divisor = 1;
    b
}

/// The PowerVR's claim: raw words, which the vertex shader decodes.
static RAW: YakoglBackend = backend(gles_attribf_bit(GLES_ATTRIBF_RAW));
/// No raw words: the GL core converts such an array to the input's width.
static CONVERT: YakoglBackend = backend(0);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: all tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &RAW;
            yakogl::shaderc::g_shaderc = &SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    DRAWS.lock().unwrap().clear();
    g
}

/* ---- programs and arrays --------------------------------------------------- */

fn shader(kind: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// A linked program in use, its attributes at the locations of `bind`.
fn program(vs: &str, bind: &[(&str, GLuint)]) -> GLuint {
    let fs = "#version 300 es\nprecision mediump float; in vec4 v; out vec4 f; void main() { f = v; }";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        for (n, l) in bind {
            glBindAttribLocation(p, *l, CString::new(*n).unwrap().as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs} did not link");
        glUseProgram(p);
        p
    }
}

/// Component `c` of vertex `n` of the array at location `loc`: a small whole
/// number (GL_FIXED and GL_FLOAT hold it exactly), no two alike.
fn value(loc: u32, n: usize, c: usize) -> f32 {
    (1 + loc as usize * 64 + n * 8 + c) as f32
}

/// Location `loc` reads a buffer array of `size` components of type `ty`.
fn array(loc: GLuint, size: GLint, ty: GLenum) {
    let bytes: Vec<u8> = (0..VERTS)
        .flat_map(|n| (0..size as usize).map(move |c| value(loc, n, c)))
        .flat_map(|x| match ty {
            GL_FIXED => ((x as i32) << 16).to_le_bytes().to_vec(),
            GL_SHORT => (x as i16).to_le_bytes().to_vec(),
            _ => x.to_le_bytes().to_vec(),
        })
        .collect();
    // SAFETY: plain GL calls; the data outlives glBufferData.
    unsafe {
        let mut buf = 0;
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_ARRAY_BUFFER, buf);
        glBufferData(GL_ARRAY_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(loc, size, ty, GL_FALSE as GLboolean, 0, core::ptr::null());
        glEnableVertexAttribArray(loc);
    }
}

/// What an input reads at vertex `n` from `array(loc, size, _)`: the array's
/// components, then GL's 0, 0, 0, 1.
fn reads(loc: u32, size: usize, n: usize) -> [f32; 4] {
    core::array::from_fn(|c| if c < size { value(loc, n, c) } else { [0.0, 0.0, 0.0, 1.0][c] })
}

fn draw(b: &'static YakoglBackend) -> Drawn {
    // SAFETY: the tests are serialised by `context`; plain GL calls.
    unsafe {
        yakogl::backend::g_backend = b;
        glDrawArrays(GL_POINTS, 0, VERTS as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR);
        yakogl::backend::g_backend = &RAW;
    }
    let mut all = DRAWS.lock().unwrap();
    assert_eq!(all.len(), 1, "one draw reached the back end");
    all.pop().unwrap()
}

fn done(p: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        for i in 0..16 {
            glDisableVertexAttribArray(i);
        }
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/* ---- the property ---------------------------------------------------------- */

/// Each attribute row of the record: (location, components, register).
fn rows(sh: &ShcShader) -> Vec<(u8, u8, u8)> {
    let mut r: Vec<_> =
        sh.attribs[..sh.num_attribs as usize].iter().map(|a| (a.location, a.components, a.vi_reg)).collect();
    r.sort_unstable();
    r
}

/// The registers vertex `n`'s fetch writes, each once: the DMAs at the
/// record's registers and within its widths, then the ids.
fn fetched(d: &Drawn, n: usize) -> BTreeMap<usize, u32> {
    let rows = rows(&d.vs);
    assert_eq!(d.dmas.len(), rows.len(), "one DMA a record row");
    let mut regs = BTreeMap::new();
    let mut put = |r: usize, w: u32| assert!(regs.insert(r, w).is_none(), "register {r} is written twice: {rows:?}");
    for (reg, words) in &d.dmas {
        let row = rows.iter().find(|r| r.2 == *reg).unwrap_or_else(|| panic!("a DMA to {reg}, no row's: {rows:?}"));
        assert!(words[n].len() <= usize::from(row.1), "{} dwords into {row:?}", words[n].len());
        for (c, w) in words[n].iter().enumerate() {
            put(usize::from(*reg) + c, *w);
        }
    }
    for (reg1, w) in [(d.vs.vs_vertex_id_reg1, n as u32), (d.vs.vs_instance_id_reg1, 0)] {
        if reg1 != 0 {
            put(usize::from(reg1) - 1, w);
        }
    }
    regs
}

/// (`gl_Position`, `v`) at vertex `n`: the shader run with only the fetched
/// registers filled.
fn run(d: &Drawn, n: usize) -> ([f32; 4], [f32; 4]) {
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    for (r, w) in fetched(d, n) {
        inp.vtxin[r] = w;
    }
    let image: Vec<u8> = d.vs.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    let out = usc_exec::run_binary(&image, &inp, true).expect("the model runs it");
    let v = u32::from(d.vs.varyings[..d.vs.num_varyings as usize].first().expect("v is written").vtxout_off);
    let at = |base: u32| core::array::from_fn(|c| f32::from_bits(*out.get(&(base + c as u32)).expect("written")));
    (at(0), at(v))
}

/* ---- the tests -------------------------------------------------------------- */

/// glmark2 terrain's set, 3 + 3 + 3 + 2 components: 11 registers, 3 units of
/// 16 bytes a vertex (four registers a location gave 14, 4 units).
#[test]
fn terrain_s_attributes_take_eleven_registers() {
    let _g = context();
    let vs = "#version 300 es\nin vec3 position; in vec3 normal; in vec3 tangent; in vec2 uv; out vec4 v;\n\
              void main() { gl_Position = vec4(position, normal.x); v = vec4(normal.yz, tangent.x, tangent.z) \
              + vec4(uv, tangent.y, 0.0); }";
    let p = program(vs, &[("position", 0), ("normal", 1), ("tangent", 2), ("uv", 3)]);
    for (loc, size) in [(0, 3), (1, 3), (2, 3), (3, 2)] {
        array(loc, size, GL_FLOAT);
    }
    let d = draw(&RAW);
    assert_eq!(rows(&d.vs), [(0, 3, 0), (1, 3, 3), (2, 3, 6), (3, 2, 9)]);
    for n in 0..VERTS {
        assert_eq!(fetched(&d, n).into_keys().collect::<Vec<_>>(), (0..11).collect::<Vec<_>>());
        let x = |l, c| value(l, n, c);
        let (pos, v) = run(&d, n);
        assert_eq!(pos, [x(0, 0), x(0, 1), x(0, 2), x(1, 0)]);
        assert_eq!(v, [x(1, 1) + x(3, 0), x(1, 2) + x(3, 1), x(2, 0) + x(2, 1), x(2, 2)]);
    }
    done(p);
}

/// The width is the declared one: an attribute read in one component keeps
/// its three registers (the fetch moves them all), and a declared one the
/// program never reads takes none.
#[test]
fn a_location_is_as_wide_as_declared_and_an_unread_one_takes_nothing() {
    let _g = context();
    let vs = "#version 300 es\nin vec2 a; in vec4 unread; in vec3 b; in float c; out vec4 v;\n\
              void main() { gl_Position = vec4(a, 0.0, 1.0); v = vec4(b.y, c, 0.0, 0.0); }";
    let p = program(vs, &[("a", 0), ("unread", 1), ("b", 2), ("c", 3)]);
    for (loc, size) in [(0, 2), (1, 4), (2, 3), (3, 1)] {
        array(loc, size, GL_FLOAT);
    }
    let d = draw(&RAW);
    assert_eq!(rows(&d.vs), [(0, 2, 0), (2, 3, 2), (3, 1, 5)]);
    for n in 0..VERTS {
        let (pos, v) = run(&d, n);
        assert_eq!(pos, [value(0, n, 0), value(0, n, 1), 0.0, 1.0]);
        assert_eq!(v, [value(2, n, 1), value(3, n, 0), 0.0, 0.0]);
    }
    done(p);
}

/// Arrays of 1 to 4 components into inputs of 1 to 4, in place, as raw words
/// and converted, and no array at all: the fetch stays inside the input's
/// registers and the missing components read 0, 0, 0, 1. `after` is the
/// neighbour an over-long fetch would overwrite: four GL_FIXED components
/// are four raw dwords, whatever the input holds.
#[test]
fn an_array_wider_or_narrower_than_the_input_stays_in_its_registers() {
    let _g = context();
    for width in 1..=4usize {
        let ty = ["float", "vec2", "vec3", "vec4"][width - 1];
        /* b.xyzw, GL's fill beyond the input being the shader's own */
        let b = ["vec4(b, 0.0, 0.0, 1.0)", "vec4(b, 0.0, 1.0)", "vec4(b, 1.0)", "b"][width - 1];
        let vs = format!(
            "#version 300 es\nin vec2 a; in {ty} b; in vec3 after; out vec4 v;\n\
             void main() {{ gl_Position = vec4(a.y, after); v = {b}; }}"
        );
        let p = program(&vs, &[("a", 0), ("b", 1), ("after", 2)]);
        array(0, 2, GL_FLOAT);
        array(2, 3, GL_FLOAT);
        let check = |what: &str, want: &dyn Fn(usize) -> [f32; 4]| {
            for be in [&RAW, &CONVERT] {
                let d = draw(be);
                let w = width as u8;
                assert_eq!(rows(&d.vs), [(0, 2, 0), (1, w, 2), (2, 3, 2 + w)], "{what}");
                for n in 0..VERTS {
                    let (pos, v) = run(&d, n);
                    assert_eq!(pos, [value(0, n, 1), value(2, n, 0), value(2, n, 1), value(2, n, 2)], "{what}");
                    assert_eq!(v, want(n), "{what}, vertex {n}");
                }
            }
        };
        for ty in [GL_FLOAT, GL_FIXED, GL_SHORT] {
            for size in 1..=4usize {
                array(1, size as GLint, ty);
                let want = |n| {
                    let a = reads(1, size, n);
                    core::array::from_fn(|c| if c < width { a[c] } else { [0.0, 0.0, 0.0, 1.0][c] })
                };
                check(&format!("{size} x {ty:#x} into {width}"), &want);
            }
        }
        // SAFETY: plain GL calls.
        unsafe {
            glDisableVertexAttribArray(1);
            glVertexAttrib4f(1, 5.0, 6.0, 7.0, 8.0);
        }
        let constant =
            |_| core::array::from_fn(|c| if c < width { [5.0, 6.0, 7.0, 8.0][c] } else { [0.0, 0.0, 0.0, 1.0][c] });
        check(&format!("no array into {width}"), &constant);
        done(p);
    }
}

/// A matrix is one location a column, each as wide as a column has rows, all
/// of them placed when any is read; the ids follow every attribute register,
/// the last column's too though nothing reads it.
#[test]
fn a_matrix_takes_its_columns_and_the_ids_follow() {
    let _g = context();
    for (ty, cols, height) in [("mat3", 3u8, 3u8), ("mat2", 2, 2), ("mat2x4", 2, 4), ("mat4x2", 4, 2)] {
        for ids in ["gl_VertexID", "gl_InstanceID", "gl_VertexID + 16 * gl_InstanceID"] {
            let vs = format!(
                "#version 300 es\nin vec3 a; in {ty} m; out vec4 v;\n\
                 void main() {{ gl_Position = vec4(a, 1.0); v = vec4(m[0][0], m[0][1], float({ids}), 1.0); }}"
            );
            let what = format!("{ty}, {ids}");
            let p = program(&vs, &[("a", 0), ("m", 1)]);
            array(0, 3, GL_FLOAT);
            for c in 0..cols {
                array(GLuint::from(1 + c), GLint::from(height), GL_FLOAT);
            }
            let d = draw(&RAW);
            let mut want = vec![(0, 3, 0)];
            want.extend((0..cols).map(|c| (1 + c, height, 3 + c * height)));
            assert_eq!(rows(&d.vs), want, "{what}");
            let past = 3 + cols * height;
            let (vid, iid) = (ids.contains("Vertex"), ids.contains("Instance"));
            let reg1 = |on: bool, r: u8| if on { r + 1 } else { 0 };
            assert_eq!(
                (d.vs.vs_vertex_id_reg1, d.vs.vs_instance_id_reg1),
                (reg1(vid, past), reg1(iid, past + u8::from(vid))),
                "{what}: the ids"
            );
            for n in 0..VERTS {
                let id = if vid { n as f32 } else { 0.0 };
                let (pos, v) = run(&d, n);
                assert_eq!(pos, [value(0, n, 0), value(0, n, 1), value(0, n, 2), 1.0], "{what}");
                assert_eq!(v, [value(1, n, 0), value(1, n, 1), id, 1.0], "{what}, vertex {n}");
            }
            done(p);
        }
    }
}
