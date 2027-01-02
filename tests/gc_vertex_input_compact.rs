// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000: a vertex shader's attributes arrive in registers 0..N without a
//! gap, whatever their locations, and `gl_VertexID` in register N (issue #24).
//!
//! The compiler used an attribute's location as its register, so a program
//! whose first used attribute was at location 1 left t0 without a vertex
//! element, and the GC7000UL hung on such a draw when it also read
//! `gl_VertexID` (gl_test case 285 on the Armadillo-X2). Mesa's etnaviv
//! numbers the inputs compactly; so does `src/shaderc/online/select.rs` now.
//!
//! Each case draws once with the real GL core and the real Vivante back end
//! over a stand-in OSAL that keeps every submitted stream. From the stream
//! come the registers the front end fills (VS_INPUT, VS_INPUT_COUNT, ID_CONFIG).
//! The draw's shader words then run on the host interpreter (`tests/common`)
//! with each element's value in its register and every other register
//! poisoned, and must compute the position the source says. Every attribute
//! is fed as a constant, from a buffer and from client memory.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_vertex_input_compact
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesAttrib, GlesDraw, YakoglBackend};
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttrib4f, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_VIV_CONST_LITERAL};
use yakogl::vivante::backend::{gc_init, gc_refused_draws, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

mod common;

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

/* ---- the draw as the back end is handed it ----------------------------------------- */

/// One draw: its elements' values in element order, and its vertex shader.
struct Drawn {
    values: Vec<[u32; 4]>,
    words: Vec<u32>,
    consts: Vec<[u32; 4]>,
    pos_reg: u8,
}

static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// The value an element fetches for vertex 0, widened with (0, 0, 0, 1).
fn element_value(a: &GlesAttrib) -> [u32; 4] {
    let mut v = [0, 0, 0, 1.0f32.to_bits()];
    let n = a.components as usize;
    let bytes = if a.cpu.is_null() {
        gpu_bytes(a.buffer_gpu + a.offset as u64, 4 * n)
    } else {
        // SAFETY: the core hands over at least one element at `cpu`.
        unsafe { core::slice::from_raw_parts(a.cpu as *const u8, 4 * n) }.to_vec()
    };
    for (d, b) in v.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *d = u32::from_le_bytes(*b);
    }
    v
}

fn shader_of(vs: &ShcShader) -> (Vec<u32>, Vec<[u32; 4]>) {
    let n = vs.viv.const_count as usize;
    let mut consts = vec![[0u32; 4]; n.div_ceil(4).max(1)];
    for k in 0..n {
        // SAFETY: the shader's own count describes both regions.
        let (kind, data) = unsafe { (*vs.viv.const_contents.add(k), *vs.viv.const_data.add(k)) };
        if kind == SHC_VIV_CONST_LITERAL {
            consts[k / 4][k % 4] = data;
        }
    }
    // SAFETY: `usc` holds `usc_dw` dwords.
    (unsafe { core::slice::from_raw_parts(vs.usc, vs.usc_dw as usize) }.to_vec(), consts)
}

/// Keep what the draw names, then draw it with the real back end.
unsafe extern "C" fn recording_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw with a live vertex shader.
    let (draw, vs) = unsafe { (&*d, &*(*d).vs) };
    let (words, consts) = shader_of(vs);
    let values = draw.attribs[..draw.num_attribs as usize].iter().map(element_value).collect();
    DRAWN.lock().unwrap().push(Drawn { values, words, consts, pos_reg: vs.viv.vs_pos_out_reg });
    // SAFETY: the real back end's draw, with the caller's argument.
    unsafe { yakogl_backend_vivante.draw.expect("the back end draws")(d) }
}

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context, started empty.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics or leaked, and
    // the back end's table is plain data.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        let real = core::ptr::read(&raw const yakogl_backend_vivante);
        yakogl::backend::g_backend = Box::leak(Box::new(YakoglBackend { draw: Some(recording_draw), ..real }));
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

/// The bytes at GPU address `gpu`, `len` long, out of the stand-in's memory.
fn gpu_bytes(gpu: u64, len: usize) -> Vec<u8> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation below the address");
        let at = (gpu - base) as usize;
        // SAFETY: the allocation's words, viewed as bytes.
        let bytes = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.mem.len() * 8) };
        bytes[at..at + len].to_vec()
    })
}

/* ---- the registers the front end fills ---------------------------------------------- */

/// The vertex inputs in force at a draw.
#[derive(Debug, PartialEq)]
struct Inputs {
    /// The register of each vertex element, in element order.
    elements: Vec<u8>,
    /// The register `gl_VertexID` arrives in (its `.x`), when the draw has one.
    vertex_id: Option<u8>,
}

/// [`Inputs`] at each DRAW_INSTANCED of the submitted streams.
fn inputs(kicks: &[Vec<u32>]) -> Vec<Inputs> {
    let mut state = BTreeMap::new();
    let mut out = Vec::new();
    for words in kicks {
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    for k in 0..count {
                        state.insert((w & 0xffff) * 4 + 4 * k as u32, words[i + 1 + k]);
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    let count = state[&GC_VS_INPUT_COUNT];
                    let mut regs: Vec<u8> =
                        (0..count & 0x1f).map(|k| (state[&vs_halti5_input(k / 4)] >> (8 * (k % 4))) as u8).collect();
                    let id = state[&GC_FE_HALTI5_ID_CONFIG];
                    let vertex_id = (id & GC_ID_CONFIG_VERTEX_ID_ENABLE != 0).then(|| {
                        let reg = ((id >> 8) & 0xff) as u8 / 4;
                        assert_eq!(
                            id,
                            GC_ID_CONFIG_VERTEX_ID_ENABLE
                                | GC_ID_CONFIG_INSTANCE_ID_ENABLE
                                | id_config_vertex_id_reg(reg as u32 * 4)
                                | id_config_instance_id_reg(reg as u32 * 4 + 1)
                        );
                        assert_eq!(regs.pop(), Some(reg), "the ids are the last vertex input");
                        reg
                    });
                    out.push(Inputs { elements: regs, vertex_id });
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    out
}

/* ---- the GL calls ------------------------------------------------------------------- */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        glShaderSource(s, 1, [c.as_ptr()].as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// How the draw feeds its attributes.
#[derive(Clone, Copy, Debug)]
enum Feed {
    Constant,
    Buffer,
    Client,
}

/// Generic attribute `loc`'s value: no two locations or lanes are equal.
fn value(loc: u32) -> [f32; 4] {
    core::array::from_fn(|c| (4 * loc + c as u32 + 1) as f32)
}

/// One program: its vertex shader, glBindAttribLocation calls, and the
/// position it computes, `sum(weight * value(location)) + 1000 * gl_VertexID`.
struct Case {
    name: &'static str,
    vs: &'static str,
    binds: &'static [(&'static str, u32)],
    sum: &'static [(u32, f32)],
    /// Registers the vertex elements fill: one per location fed.
    rows: u8,
    vertex_id: bool,
}

/// Draw `case` and check the registers and the position; the shader's words.
fn check(case: &Case, feed: Feed) -> Vec<u32> {
    let what = format!("{} ({feed:?})", case.name);
    let arrays: Vec<[[f32; 4]; 3]> = (0..16).map(|loc| [value(loc); 3]).collect();
    let (inputs, drawn) = with_backend(|| {
        let es3 = case.vs.starts_with("#version 300 es");
        let fs = if es3 {
            "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n"
        } else {
            "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n"
        };
        // SAFETY: plain GL calls; the arrays outlive the draw.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, case.vs));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
            for (name, loc) in case.binds {
                let name = CString::new(*name).unwrap();
                glBindAttribLocation(p, *loc, name.as_ptr());
            }
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{what}: link");
            glUseProgram(p);
            glViewport(0, 0, 64, 64);
            for loc in 0..16u32 {
                let data = arrays[loc as usize].as_ptr() as *const c_void;
                match feed {
                    Feed::Constant => {
                        let v = value(loc);
                        glVertexAttrib4f(loc, v[0], v[1], v[2], v[3]);
                        continue;
                    }
                    Feed::Buffer => {
                        let mut b: GLuint = 0;
                        glGenBuffers(1, &mut b);
                        glBindBuffer(GL_ARRAY_BUFFER, b);
                        glBufferData(GL_ARRAY_BUFFER, 48, data, GL_STATIC_DRAW);
                        glVertexAttribPointer(loc, 4, GL_FLOAT, 0, 0, core::ptr::null());
                    }
                    Feed::Client => glVertexAttribPointer(loc, 4, GL_FLOAT, 0, 0, data),
                }
                glEnableVertexAttribArray(loc);
            }
            with_platform(|p| p.kicks.clear());
            DRAWN.lock().unwrap().clear();
            let refused = gc_refused_draws();
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the draw");
            assert_eq!(gc_refused_draws(), refused, "{what}: nothing refused");
        }
        let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
        (inputs(&kicks), core::mem::take(&mut *DRAWN.lock().unwrap()))
    });
    assert_eq!((inputs.len(), drawn.len()), (1, 1), "{what}: one draw");
    let (regs, d) = (&inputs[0], &drawn[0]);

    let mut filled = regs.elements.clone();
    filled.sort_unstable();
    assert_eq!(
        filled,
        (0..case.rows).collect::<Vec<u8>>(),
        "{what}: the elements fill registers 0..{} once each",
        case.rows
    );
    assert_eq!(regs.vertex_id, case.vertex_id.then_some(case.rows), "{what}: gl_VertexID is the next register");

    let code: Vec<_> = d
        .words
        .chunks(4)
        .map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes"))
        .collect();
    for id in 0..3u32 {
        /* a register nothing fills reads as a NaN with this payload */
        let mut init = vec![[0x7fc0_dead; 4]; 64];
        for (reg, v) in regs.elements.iter().zip(&d.values) {
            init[*reg as usize] = *v;
        }
        if let Some(r) = regs.vertex_id {
            init[r as usize] = [id, 0, 0, 0];
        }
        let common::Run::Done { regs: out, .. } = common::run(&code, &init, &d.consts) else {
            panic!("{what}: the interpreter cannot run it");
        };
        let want: [f32; 4] = core::array::from_fn(|c| {
            let fed: f32 = case.sum.iter().map(|(loc, w)| w * value(*loc)[c]).sum();
            fed + if case.vertex_id { 1000.0 * id as f32 } else { 0.0 }
        });
        assert_eq!(out[d.pos_reg as usize].map(f32::from_bits), want, "{what}: gl_Position of vertex {id}");
    }
    d.words.clone()
}

fn check_every_feed(case: &Case) -> Vec<u32> {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let words = check(case, Feed::Constant);
    for feed in [Feed::Buffer, Feed::Client] {
        assert_eq!(check(case, feed), words, "{}: one shader for every feed", case.name);
    }
    words
}

/* ---- the cases ---------------------------------------------------------------------- */

#[test]
fn locations_1_and_2_fill_registers_0_and_1() {
    check_every_feed(&Case {
        name: "locations 1 and 2",
        vs: "#version 300 es\nlayout(location = 1) in highp vec4 a;\nlayout(location = 2) in highp vec4 b;\n\
             void main() { gl_Position = a + b * 2.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(1, 1.0), (2, 2.0)],
        rows: 2,
        vertex_id: true,
    });
}

/// Arm F of gl_test case 285: the one that hung although it reads an array.
#[test]
fn locations_1_to_3_fill_registers_0_to_2() {
    check_every_feed(&Case {
        name: "locations 1 to 3, declared out of order",
        vs: "#version 300 es\nlayout(location = 3) in highp vec4 c;\nlayout(location = 1) in highp vec4 a;\n\
             layout(location = 2) in highp vec4 b;\n\
             void main() { gl_Position = a + b * 2.0 + c * 4.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(1, 1.0), (2, 2.0), (3, 4.0)],
        rows: 3,
        vertex_id: true,
    });
}

#[test]
fn locations_0_and_5_fill_registers_0_and_1() {
    check_every_feed(&Case {
        name: "locations 0 and 5",
        vs: "#version 300 es\nlayout(location = 0) in highp vec4 a;\nlayout(location = 5) in highp vec4 b;\n\
             void main() { gl_Position = a + b * 2.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(0, 1.0), (5, 2.0)],
        rows: 2,
        vertex_id: true,
    });
}

/// Every column of a matrix has a register although only two are read: the
/// GL core feeds column k to the matrix's register + k.
#[test]
fn a_matrix_above_a_gap_takes_a_register_per_column() {
    check_every_feed(&Case {
        name: "a mat4 at 4..8 between attributes at 1 and 9",
        vs:
            "#version 300 es\nlayout(location = 1) in highp vec4 a;\nlayout(location = 4) in highp mat4 m;\n\
             layout(location = 9) in highp vec4 b;\n\
             void main() { gl_Position = a + m[1] * 2.0 + m[3] * 4.0 + b * 8.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(1, 1.0), (5, 2.0), (7, 4.0), (9, 8.0)],
        rows: 6,
        vertex_id: true,
    });
}

#[test]
fn an_unused_attribute_below_the_used_ones_takes_no_register() {
    check_every_feed(&Case {
        name: "location 0 declared and not read",
        vs: "#version 300 es\nlayout(location = 0) in highp vec4 unread;\nlayout(location = 1) in highp vec4 a;\n\
             layout(location = 2) in highp vec4 b;\n\
             void main() { gl_Position = a + b * 2.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(1, 1.0), (2, 2.0)],
        rows: 2,
        vertex_id: true,
    });
}

#[test]
fn a_gap_without_gl_vertexid_is_closed_too() {
    check_every_feed(&Case {
        name: "locations 2 and 4, no gl_VertexID",
        vs: "#version 300 es\nlayout(location = 2) in highp vec4 a;\nlayout(location = 4) in highp vec4 b;\n\
             void main() { gl_Position = a + b * 2.0; }\n",
        binds: &[],
        sum: &[(2, 1.0), (4, 2.0)],
        rows: 2,
        vertex_id: false,
    });
}

/// The words of a program without a gap are those the compiler made when a
/// location was its register (main at dc53aeaea).
#[test]
fn a_program_without_a_gap_keeps_its_words() {
    let words = check_every_feed(&Case {
        name: "locations 0 to 2",
        vs: "#version 300 es\nlayout(location = 0) in highp vec4 a;\nlayout(location = 1) in highp mat2x4 m;\n\
             void main() { gl_Position = a + m[0] * 2.0 + m[1] * 4.0 + vec4(float(gl_VertexID) * 1000.0); }\n",
        binds: &[],
        sum: &[(0, 1.0), (1, 2.0), (2, 4.0)],
        rows: 3,
        vertex_id: true,
    });
    assert_eq!(words, NO_GAP_WORDS, "{words:#010x?}");
}

#[rustfmt::skip]
const NO_GAP_WORDS: [u32; 16] = [
    0x07801002, 0x39001804, 0x04000040, 0x0039000f,
    0x07801002, 0x39002804, 0x04080040, 0x0039000f,
    0x0081102d, 0x39003804, 0x40000000, 0x00000000,
    0x07801002, 0x00001804, 0x0446d040, 0x0039000f,
];

const VS_ALIASED: &str = "attribute highp vec4 a;\nattribute highp vec4 b;\nattribute highp vec4 c;\n\
                          void main() { gl_Position = a + b * 2.0 + c * 4.0; }\n";

/// GLSL ES 1.00: two attributes bound to one location read its one
/// register, fed by one element, and the location counts once.
#[test]
fn attributes_bound_to_one_location_share_its_register() {
    let words = check_every_feed(&Case {
        name: "a and b at 0, c at 1",
        vs: VS_ALIASED,
        binds: &[("a", 0), ("b", 0), ("c", 1)],
        sum: &[(0, 3.0), (1, 4.0)],
        rows: 2,
        vertex_id: false,
    });
    assert_eq!(words, ALIASED_WORDS, "as before the registers were compacted: {words:#010x?}");
    let above_a_gap = check_every_feed(&Case {
        name: "a and b at 2, c at 5",
        vs: VS_ALIASED,
        binds: &[("a", 2), ("b", 2), ("c", 5)],
        sum: &[(2, 3.0), (5, 4.0)],
        rows: 2,
        vertex_id: false,
    });
    assert_eq!(above_a_gap, words, "the same registers, so the same words");
}

#[rustfmt::skip]
const ALIASED_WORDS: [u32; 8] = [
    0x07801002, 0x39000804, 0x04000040, 0x0039000f,
    0x07801002, 0x39001804, 0x04080040, 0x0039000f,
];
