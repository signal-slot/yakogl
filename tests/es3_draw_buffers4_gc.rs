// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the product build draws four colour targets
//! (item fix-gc-draw-buffers-4, a00c5fb9f): with three, the mat4, mat4x2 and
//! mat4x3 results of the dEQP-GLES3 builtin_functions cases did not link.
//!
//! dEQP's shader executor (glsShaderExecUtil.cpp) declares one fragment
//! output per column of a mat4 / mat4x2 / mat4x3 result, at locations 0-3.
//! While `backend::DRAW_TARGETS` was 3 on the GC7000, glLinkProgram refused
//! location 3 (`check_fragment_output_locations`, src/gl/program.rs). The PE
//! has four render targets in ES 3.0 terms (Mesa etnaviv: `num_rts` 8 on a
//! HALTI2+ core, `max_render_targets = num_rts / 2` = 4,
//! etnaviv_screen.c:299-304 and :774-781 of Mesa 26.2.1; the GC7000UL here
//! is HALTI5). Unlike tests/es3_mrt4_gc.rs, this file leaves
//! `backend::HOST_DRAW_TARGETS` unset: it pins what the product build
//! answers and draws.
//!
//! - GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS are at least 4;
//! - a program with outputs at locations 0-3 links, in the executor's shape
//!   (`highp uvec4`) and as four `vec4`;
//! - a draw into four RGBA8 colour attachments programs four render targets:
//!   RT1..3 in the 8-RT bank with their own address and format, RT_COUNT(3),
//!   and four output registers in PS_OUTPUT_REG;
//! - the family's own cases, in the shape dEQP's shader executor gives them
//!   (`VertexShaderExecutor` and `FragmentShaderExecutor`,
//!   glsShaderExecUtil.cpp): `matrixCompMult`, `outerProduct` and
//!   `transpose` with mat4, mat4x2 and mat4x3 results, at lowp, mediump and
//!   highp, the inputs as attributes and flat varyings, the result as four
//!   `highp uvecR` outputs written with `floatBitsToUint`, drawn as points
//!   into four RG32UI (two rows) or RGBA32UI renderbuffers and read back as
//!   RGBA_INTEGER / UNSIGNED_INT from each attachment. Every GL error the
//!   executor checks is GL_NO_ERROR; RG32UI is four hardware targets and
//!   RGBA32UI eight (two G32R32 planes an attachment, `hw_target_list`);
//!   and the register each hardware target stores holds its column's bits
//!   when the lane-faithful interpreter of `tests/common` runs the drawn
//!   vertex program for the first point and the fragment program on what
//!   `link()` paired. tests/es3_builtin_four_outputs_gc.rs reads the stored
//!   words back for the fragment stage alone (uniform inputs, one quad).
//!
//! The GPU draws nothing here: the stand-in OSAL keeps every stream, and
//! what a board's PE stores is the board's to show (the dEQP cases pass on
//! the X2).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_draw_buffers4_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run, Run};
use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{ShcShader, ShcVivIo, SHC_VIV_CONST_LITERAL, SHC_VIV_NO_REG};
use yakogl::vivante::backend::pe_color_format;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every stream kept -------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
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
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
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
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, the build's
/// own draw-target count (no host stand-in), and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table();
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_int_rt_mrt_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const SIZE: u32 = 16;

fn renderbuffer(internal: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, SIZE as GLsizei, SIZE as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage(0x{internal:x})");
    rb
}

/// A framebuffer with a renderbuffer of each of `formats` at colour
/// attachments 0.., and `bufs` as its draw buffers.
fn framebuffer(formats: &[GLenum], bufs: &[GLenum]) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, &f) in formats.iter().enumerate() {
            let rb = renderbuffer(f);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
}

const A: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The register writes of the streams kicked since `mark`.
fn since(mark: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[mark..].iter().flat_map(|k| writes(k)).collect())
}

/// Finish, and the number of streams kicked so far.
fn mark() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// Draw the quad with `fs` over the whole target, finish, and return the GL
/// error and the register writes of the streams kicked.
fn draw(fs: &str, blend: bool) -> (GLenum, Vec<(u32, u32)>) {
    let m = mark();
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glUseProgram(program(fs));
        if blend {
            glEnable(GL_BLEND);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        } else {
            glDisable(GL_BLEND);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glGetError()
    };
    let w = {
        mark();
        since(m)
    };
    (e, w)
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// A fragment shader writing one output a target, `types[i]` its GLSL type.
fn fs_outputs(types: &[&str]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    for (i, t) in types.iter().enumerate() {
        s += &format!("layout(location = {i}) out {t} o{i};\n");
    }
    s += "void main() {\n";
    for (i, t) in types.iter().enumerate() {
        let v = match *t {
            "uvec4" => format!("uvec4({}u, 2u, 3u, 4u)", i + 1),
            _ => format!("vec4(0.{}, 0.5, 0.25, 0.75)", i + 1),
        };
        s += &format!("  o{i} = {v};\n");
    }
    s + "}\n"
}

/// What the back end programs for a target of surface `format` and `SIZE`
/// pixels wide: the RT_CONFIG of the 8-RT bank.
fn bank_config(format: u8) -> u32 {
    let (fmt, _) = pe_color_format(format);
    let pitch = (SIZE * gles_surf_bytes_per_pixel(format)).next_multiple_of(64);
    rt_config_stride(pitch) | rt_config_format(fmt)
}

/// Byte `k` of PS_OUTPUT_REG: the register hardware target `k` reads.
fn out_reg(w: &[(u32, u32)], k: u32) -> u32 {
    (last(w, GC_PS_OUTPUT_REG).expect("PS_OUTPUT_REG is written") >> (8 * k)) & 0xff
}

fn rt_count(w: &[(u32, u32)]) -> u32 {
    (last(w, GC_PS_CONTROL).expect("PS_CONTROL is written") >> 8) & 0x7
}

/// The four-target facts every draw here shares: RT1..3 are in the bank with
/// their own address and `formats[k]`'s format, RT_COUNT is 3, and the four
/// outputs sit in four different registers (a fourth that fell back to the
/// first would show as equal bytes).
fn assert_four_targets(w: &[(u32, u32)], formats: &[u8; 4]) {
    for rt in 1..4u32 {
        let addr = last(w, pe_rt_addr_8_pipe(rt, 0)).unwrap_or_else(|| panic!("RT{rt}: no address written"));
        assert_ne!(addr, 0, "RT{rt}: address 0");
        /* one pixel pipe on this part: the bank has pipe 0 only (Mesa writes one per pixel pipe) */
        assert_eq!(last(w, pe_rt_addr_8_pipe(rt, 1)), None, "RT{rt}: one pixel pipe");
        assert_eq!(last(w, pe_rt_config_8(rt)), Some(bank_config(formats[rt as usize])), "RT{rt}: stride and format");
    }
    let addrs: Vec<u32> = (1..4u32).map(|rt| last(w, pe_rt_addr_8_pipe(rt, 0)).unwrap()).collect();
    assert!(addrs[0] != addrs[1] && addrs[1] != addrs[2] && addrs[0] != addrs[2], "three surfaces: {addrs:x?}");
    assert_eq!(rt_count(w), 3, "RT_COUNT(3): four targets");
    let regs: Vec<u32> = (0..4).map(|k| out_reg(w, k)).collect();
    assert!(regs.windows(2).all(|p| p[0] < p[1]), "four outputs, four registers in output order: {regs:?}");
}

/* ---- the tests -------------------------------------------------------------- */

fn geti(pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: a plain GL call with one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetIntegerv(0x{pname:x})");
    v
}

/// ES 3.0 Table 6.34: GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS are
/// at least 4, and the build's own count says the same.
#[test]
fn the_build_answers_four_draw_buffers() {
    on_gc7000(|| {
        assert_eq!(HOST_DRAW_TARGETS.load(std::sync::atomic::Ordering::Relaxed), 0, "no host stand-in");
        const { assert!(DRAW_TARGETS >= 4, "DRAW_TARGETS is below 4") };
        assert!(draw_targets() >= 4);
        assert!(geti(GL_MAX_DRAW_BUFFERS) >= 4, "GL_MAX_DRAW_BUFFERS");
        assert!(geti(GL_MAX_COLOR_ATTACHMENTS) >= 4, "GL_MAX_COLOR_ATTACHMENTS");
    });
}

/// The executor's shape for a four-column result: `highp uvec4` outputs at
/// locations 0-3, and the same with `vec4`. Both link.
#[test]
fn outputs_at_locations_0_to_3_link() {
    on_gc7000(|| {
        program(&fs_outputs(&["uvec4"; 4]));
        program(&fs_outputs(&["vec4"; 4]));
    });
}

/// Four RGBA8 colour attachments, one draw: four render targets programmed.
#[test]
fn a_draw_into_four_attachments_programs_four_targets() {
    on_gc7000(|| {
        framebuffer(&[GL_RGBA8; 4], &A);
        let (e, w) = draw(&fs_outputs(&["vec4"; 4]), false);
        assert_eq!(e, GL_NO_ERROR, "draw");
        assert_four_targets(&w, &[GLES_SURF_RGBA8888; 4]);
    });
}

/* ---- dEQP's shader executor, as glsShaderExecUtil.cpp writes it ------------ */

/// One builtin_functions.precision case of the family: the statement, its
/// inputs' GLSL types, and the four-column result type.
struct Case {
    name: &'static str,
    stmt: &'static str,
    inputs: &'static [&'static str],
    out: &'static str,
}

/// The nine four-column shapes: transpose, outerProduct and matrixCompMult,
/// each with a mat4, mat4x2 and mat4x3 result.
const CASES: [Case; 9] = [
    Case {
        name: "matrixcompmult.mat4",
        stmt: "out0 = matrixCompMult(in0, in1);",
        inputs: &["mat4", "mat4"],
        out: "mat4",
    },
    Case {
        name: "matrixcompmult.mat4x2",
        stmt: "out0 = matrixCompMult(in0, in1);",
        inputs: &["mat4x2", "mat4x2"],
        out: "mat4x2",
    },
    Case {
        name: "matrixcompmult.mat4x3",
        stmt: "out0 = matrixCompMult(in0, in1);",
        inputs: &["mat4x3", "mat4x3"],
        out: "mat4x3",
    },
    Case { name: "outerproduct.mat4", stmt: "out0 = outerProduct(in0, in1);", inputs: &["vec4", "vec4"], out: "mat4" },
    Case {
        name: "outerproduct.mat4x2",
        stmt: "out0 = outerProduct(in0, in1);",
        inputs: &["vec2", "vec4"],
        out: "mat4x2",
    },
    Case {
        name: "outerproduct.mat4x3",
        stmt: "out0 = outerProduct(in0, in1);",
        inputs: &["vec3", "vec4"],
        out: "mat4x3",
    },
    Case { name: "transpose.mat4", stmt: "out0 = transpose(in0);", inputs: &["mat4"], out: "mat4" },
    Case { name: "transpose.mat4x2", stmt: "out0 = transpose(in0);", inputs: &["mat2x4"], out: "mat4x2" },
    Case { name: "transpose.mat4x3", stmt: "out0 = transpose(in0);", inputs: &["mat3x4"], out: "mat4x3" },
];

/// `(columns, rows)` of a GLSL float type: `vecN` is one column of N rows,
/// `matC` and `matCxR` are C columns.
fn shape(ty: &str) -> (usize, usize) {
    if let Some(n) = ty.strip_prefix("vec") {
        return (1, n.parse().unwrap());
    }
    let d = ty.strip_prefix("mat").unwrap();
    match d.split_once('x') {
        Some((c, r)) => (c.parse().unwrap(), r.parse().unwrap()),
        None => (d.parse().unwrap(), d.parse().unwrap()),
    }
}

/// `layout(location = 0..3) out highp uvecR o_out0_c;` and their assignments
/// (generateFragShaderOutputDecl / generateFragShaderOutAssign; an ES
/// context has no float targets, so `useIntOutputs`).
fn exec_outputs(out: &str, value: &str) -> (String, String) {
    let rows = shape(out).1;
    let (mut decl, mut assign) = (String::new(), String::new());
    for c in 0..4 {
        decl += &format!("layout(location = {c}) out highp uvec{rows} o_out0_{c};\n");
        assign += &format!("\to_out0_{c} = floatBitsToUint({value}[{c}]);\n");
    }
    (decl, assign)
}

/// The executor's program for `case` at precision `p`: the vertex variant
/// (VertexShaderExecutor: the statement in the vertex shader, its result a
/// flat varying, a pass-through fragment shader) or the fragment variant
/// (FragmentShaderExecutor: the inputs flat varyings of a pass-through
/// vertex shader, the statement in the fragment shader).
fn exec_shaders(case: &Case, p: &str, vertex: bool) -> (String, String) {
    let head = format!("#version 300 es\nprecision {p} float;\n\n");
    let inputs: Vec<(String, &str)> = case.inputs.iter().enumerate().map(|(i, t)| (format!("in{i}"), *t)).collect();
    let mut vs = head.clone() + "in highp vec4 a_position;\n";
    for (n, t) in &inputs {
        vs += &format!("in {p} {t} a_{n};\n");
    }
    let mut fs = head;
    if vertex {
        vs += &format!("flat out {p} {} vtx_out_out0;\n", case.out);
        vs += "\nvoid main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n\n";
        for (n, t) in &inputs {
            vs += &format!("\t{p} {t} {n} = a_{n};\n");
        }
        vs += &format!("\t{p} {} out0;\n\t{}\n\tvtx_out_out0 = out0;\n}}\n", case.out, case.stmt);
        let (decl, assign) = exec_outputs(case.out, "vtx_out_out0");
        fs += &format!("flat in {p} {} vtx_out_out0;\n{decl}\nvoid main (void)\n{{\n{assign}}}\n", case.out);
    } else {
        for (n, t) in &inputs {
            vs += &format!("flat out {p} {t} vtx_out_{n};\n");
        }
        vs += "\nvoid main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
        for (n, _) in &inputs {
            vs += &format!("\tvtx_out_{n} = a_{n};\n");
        }
        vs += "}\n";
        for (n, t) in &inputs {
            fs += &format!("flat in {p} {t} vtx_out_{n};\n");
        }
        let (decl, assign) = exec_outputs(case.out, "out0");
        fs += &decl;
        fs += "\nvoid main (void)\n{\n";
        for (n, t) in &inputs {
            fs += &format!("\t{p} {t} {n} = vtx_out_{n};\n");
        }
        fs += &format!("\t{p} {} out0;\n\t{}\n{assign}}}\n", case.out, case.stmt);
    }
    (vs, fs)
}

/// Compile and link `vs` + `fs`: the program, or the info log.
fn link(vs: &str, fs: &str) -> Result<GLuint, String> {
    fn log(get: unsafe extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar), o: GLuint) -> String {
        let mut log = [0 as c_char; 1024];
        // SAFETY: a plain GL call into a sized buffer it NUL-terminates.
        unsafe {
            get(o, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
            std::ffi::CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned()
        }
    }
    let compile = |ty: GLenum, text: &str| -> Result<GLuint, String> {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            if ok == 1 {
                Ok(s)
            } else {
                Err(format!("compile: {}", log(glGetShaderInfoLog, s)))
            }
        }
    };
    let (v, f) = (compile(GL_VERTEX_SHADER, vs)?, compile(GL_FRAGMENT_SHADER, fs)?);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok == 1 {
            Ok(p)
        } else {
            Err(format!("link: {}", log(glGetProgramInfoLog, p)))
        }
    }
}

/* ---- the interpreter, on the programs the draw was handed ------------------ */

/// Vertex 0's attribute columns by attribute name, set by `execute` for the
/// draw it makes; `None` outside it.
static VERTEX0: Mutex<Option<BTreeMap<String, Vec<[f32; 4]>>>> = Mutex::new(None);

/// What the interpreter made of the last draw: the fragment program's
/// register file at the point of vertex 0, or why it could not.
static FRAG_REGS: Mutex<Option<Result<Vec<[u32; 4]>, String>>> = Mutex::new(None);

fn io_name(io: &ShcVivIo) -> String {
    io.name().iter().map(|c| *c as u8 as char).collect()
}

/// One stage's code, decoded, and its constant file (literals only: these
/// programs have no uniforms).
fn decoded(s: &ShcShader) -> Result<(Vec<Instr>, Vec<[u32; 4]>), String> {
    // SAFETY: the record's code, `usc_dw` dwords, alive during the draw.
    let words = unsafe { core::slice::from_raw_parts(s.usc, s.usc_dw as usize) };
    let code = words
        .chunks(4)
        .map(|c| decode::decode_instr(&c.try_into().unwrap()).map_err(|e| format!("decode: {e:?}")))
        .collect::<Result<_, _>>()?;
    let mut consts = vec![[0u32; 4]; 512];
    for (k, (&kind, &data)) in s.viv.const_contents().iter().zip(s.viv.const_data()).enumerate() {
        if kind != SHC_VIV_CONST_LITERAL {
            return Err(format!("constant {k} is not a literal ({kind})"));
        }
        consts[k / 4][k % 4] = data;
    }
    Ok((code, consts))
}

fn interpret(code: &[Instr], init: &[[u32; 4]], consts: &[[u32; 4]]) -> Result<Vec<[u32; 4]>, String> {
    match run(code, init, consts) {
        Run::Done { regs, killed: false } => Ok(regs),
        Run::Done { .. } => Err("the fragment was killed".into()),
        Run::Unsupported(why) => Err(format!("the interpreter cannot run it: {why}")),
    }
}

/// The vertex program for vertex 0 (a matrix attribute is one input row,
/// column `c` in register `reg + c`, vivante/shader.rs), then the fragment
/// program with each input register the vertex output `link()` paired it
/// with: every input here is flat, so the value is vertex 0's.
fn model(vs: &ShcShader, fs: &ShcShader, v0: &BTreeMap<String, Vec<[f32; 4]>>) -> Result<Vec<[u32; 4]>, String> {
    let (vcode, vconsts) = decoded(vs)?;
    let mut init = vec![[0u32; 4]; 128];
    for row in &vs.viv.in_[..vs.viv.num_in as usize] {
        let name = io_name(row);
        let cols = v0.get(&name).ok_or_else(|| format!("the vertex record has an input {name} not drawn"))?;
        for (c, col) in cols.iter().enumerate() {
            init[row.reg as usize + c] = col.map(f32::to_bits);
        }
    }
    let vregs = interpret(&vcode, &init, &vconsts)?;
    let (fcode, fconsts) = decoded(fs)?;
    let mut init = vec![[0u32; 4]; 128];
    init[0] = [0.5f32, 0.5, 0.5, 1.0].map(f32::to_bits);
    for (i, row) in fs.viv.in_[..fs.viv.num_in as usize].iter().enumerate() {
        if row.is_pad() {
            continue;
        }
        let vr = fs.viv.vs_reg_of_in[i];
        if vr == SHC_VIV_NO_REG {
            return Err(format!("fragment input {} has no vertex output", io_name(row)));
        }
        init[row.reg as usize] = vregs[vr as usize];
    }
    interpret(&fcode, &init, &fconsts)
}

unsafe extern "C" fn t_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl::vivante::backend::yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    // SAFETY: the GL core's draw, handed on as it came.
    let rc = unsafe { real(d) };
    let v0 = VERTEX0.lock().unwrap().clone();
    // SAFETY: as above; the records live for the call.
    let d = unsafe { &*d };
    if let (Some(v0), false, false) = (v0, d.vs.is_null(), d.fs.is_null()) {
        // SAFETY: non-null records of the program drawn.
        let (vs, fs) = unsafe { (&*d.vs, &*d.fs) };
        *FRAG_REGS.lock().unwrap() = Some(model(vs, fs, &v0));
    }
    rc
}

/// A copy of the Vivante table whose `draw` runs the interpreter as well.
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl::vivante::backend::yakogl_backend_vivante) };
        t.name = c"es3-draw-buffers4-gc".as_ptr() as *const c_char;
        t.draw = Some(t_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/* ---- the executor's draw ---------------------------------------------------- */

/// Points the executor draws: one value a pixel, on one row.
const VALUES: usize = 16;

/// Vertex `v`'s value of input `i` of type `ty`, columns of four lanes (the
/// rows past the type's are 0). Dyadic, so every product is exact, and
/// every element of every input differs.
fn input_value(i: usize, ty: &str, v: usize) -> Vec<[f32; 4]> {
    let (cols, rows) = shape(ty);
    (0..cols)
        .map(|c| {
            core::array::from_fn(|r| if r < rows { 0.5 + (i * 16 + c * 4 + r) as f32 / 8.0 + v as f32 } else { 0.0 })
        })
        .collect()
}

/// The case's result for the inputs, as columns of four lanes.
fn expected(case: &Case, ins: &[Vec<[f32; 4]>]) -> Vec<[f32; 4]> {
    let (cols, rows) = shape(case.out);
    let mut out = vec![[0f32; 4]; cols];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, x) in col.iter_mut().enumerate().take(rows) {
            *x = match case.stmt {
                s if s.contains("matrixCompMult") => ins[0][c][r] * ins[1][c][r],
                s if s.contains("outerProduct") => ins[0][0][r] * ins[1][0][c],
                _ => ins[0][r][c],
            };
        }
    }
    out
}

/// FragmentOutExecutor::execute for one case: four RGBA32UI (RG32UI for
/// two rows) renderbuffers at attachments 0-3, the draw buffers, one point a
/// value, then each attachment read back as RGBA_INTEGER / UNSIGNED_INT.
/// Every GL error the executor checks is GL_NO_ERROR, the draw programs
/// the executor's targets, and the register each hardware target stores
/// holds its column's bits when the interpreter runs the drawn programs.
fn execute(case: &Case, p: &str, vertex: bool) {
    let what = format!("{}.{p}_{}", case.name, if vertex { "vertex" } else { "fragment" });
    let (vs, fs) = exec_shaders(case, p, vertex);
    let prog = link(&vs, &fs).unwrap_or_else(|e| panic!("{what}: {e}\n--- vs\n{vs}--- fs\n{fs}"));
    let rows = shape(case.out).1;
    let internal = if rows == 2 { GL_RG32UI } else { GL_RGBA32UI };
    let w = VALUES as GLsizei;
    let positions: Vec<f32> = (0..VALUES).flat_map(|i| [-1.0 + 2.0 * (i as f32 + 0.5) / VALUES as f32, 0.0]).collect();
    /* client arrays: each input's columns, vertex after vertex, tightly packed */
    let arrays: Vec<Vec<f32>> = case
        .inputs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let rows = shape(t).1;
            (0..VALUES)
                .flat_map(|v| input_value(i, t, v).into_iter().flat_map(move |c| c.into_iter().take(rows)))
                .collect()
        })
        .collect();
    let ins: Vec<Vec<[f32; 4]>> = case.inputs.iter().enumerate().map(|(i, t)| input_value(i, t, 0)).collect();
    let mut v0: BTreeMap<String, Vec<[f32; 4]>> =
        ins.iter().enumerate().map(|(i, cols)| (format!("a_in{i}"), cols.clone())).collect();
    v0.insert("a_position".into(), vec![[positions[0], positions[1], 0.0, 1.0]]);
    *VERTEX0.lock().unwrap() = Some(v0);
    *FRAG_REGS.lock().unwrap() = None;
    let m = mark();
    // SAFETY: plain GL calls; every client array outlives the draw (glFinish in `mark`).
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut rbs = [0u32; 4];
        glGenRenderbuffers(4, rbs.as_mut_ptr());
        for (k, rb) in rbs.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, *rb);
            glRenderbufferStorage(GL_RENDERBUFFER, internal, w, 1);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as u32, GL_RENDERBUFFER, *rb);
        }
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        assert_eq!(err(), GL_NO_ERROR, "{what}: Failed to set up framebuffer object");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
        glDrawBuffers(4, A.as_ptr());
        assert_eq!(err(), GL_NO_ERROR, "{what}: glDrawBuffers()");

        glViewport(0, 0, w, 1);
        glUseProgram(prog);
        let pos = glGetAttribLocation(prog, c"a_position".as_ptr());
        assert!(pos >= 0, "{what}: a_position");
        glEnableVertexAttribArray(pos as GLuint);
        glVertexAttribPointer(pos as GLuint, 2, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
        let mut used = vec![pos as GLuint];
        for (i, t) in case.inputs.iter().enumerate() {
            let name = CString::new(format!("a_in{i}")).unwrap();
            let loc = glGetAttribLocation(prog, name.as_ptr());
            assert!(loc >= 0, "{what}: a_in{i}");
            let (cols, rows) = shape(t);
            let stride = (cols * rows * 4) as GLsizei;
            for c in 0..cols {
                let at = loc as GLuint + c as GLuint;
                glEnableVertexAttribArray(at);
                glVertexAttribPointer(
                    at,
                    rows as GLint,
                    GL_FLOAT,
                    0,
                    stride,
                    arrays[i].as_ptr().add(c * rows) as *const c_void,
                );
                used.push(at);
            }
        }
        glDrawArrays(GL_POINTS, 0, w);
        assert_eq!(err(), GL_NO_ERROR, "{what}: Error in draw");

        let mut px = vec![0u32; VALUES * 4];
        for k in 0..4u32 {
            glReadBuffer(GL_COLOR_ATTACHMENT0 + k);
            glReadPixels(0, 0, w, 1, GL_RGBA_INTEGER, GL_UNSIGNED_INT, px.as_mut_ptr() as *mut c_void);
            assert_eq!(err(), GL_NO_ERROR, "{what}: Reading pixels, attachment {k}");
        }
        for at in used {
            glDisableVertexAttribArray(at);
        }
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(4, rbs.as_ptr());
        glDeleteFramebuffers(1, &fb);
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    mark();
    *VERTEX0.lock().unwrap() = None;
    let w = since(m);

    /* the hardware targets: four for RG32UI; for RGBA32UI two G32R32 planes
     * an attachment, R,G planes 0-3 and B,A planes 4-7 (`hw_target_list`) */
    let (fmt, _) = pe_color_format(if rows == 2 { GLES_SURF_RG32UI } else { GLES_SURF_RGBA32UI });
    let targets: Vec<(usize, usize)> = if rows == 2 {
        (0..4).map(|c| (c, 0)).collect()
    } else {
        (0..4).map(|c| (c, 0)).chain((0..4).map(|c| (c, 1))).collect()
    };
    let config = rt_config_stride((VALUES as u32 * 8).next_multiple_of(64)) | rt_config_format(fmt);
    let mut addrs: Vec<u32> = (1..targets.len() as u32)
        .map(|rt| {
            assert_eq!(last(&w, pe_rt_config_8(rt)), Some(config), "{what}: RT{rt}: stride and format");
            last(&w, pe_rt_addr_8_pipe(rt, 0)).unwrap_or_else(|| panic!("{what}: RT{rt}: no address"))
        })
        .collect();
    addrs.sort_unstable();
    addrs.dedup();
    assert_eq!(addrs.len(), targets.len() - 1, "{what}: one surface a target");
    assert!(!addrs.contains(&0), "{what}: a target at address 0");
    assert_eq!(rt_count(&w) as usize, targets.len() - 1, "{what}: RT_COUNT");

    let regs = FRAG_REGS.lock().unwrap().take().unwrap_or_else(|| panic!("{what}: the draw ran no program"));
    let regs = regs.unwrap_or_else(|e| panic!("{what}: {e}\n--- vs\n{vs}--- fs\n{fs}"));
    let out_reg = [last(&w, GC_PS_OUTPUT_REG).unwrap_or(0), last(&w, GC_PS_OUTPUT_REG2).unwrap_or(0)];
    let want = expected(case, &ins);
    for (rt, &(col, plane)) in targets.iter().enumerate() {
        let reg = (out_reg[rt / 4] >> (8 * (rt % 4))) & 0x7f;
        let got = &regs[reg as usize][..2];
        let lanes = [want[col][2 * plane], want[col][2 * plane + 1]].map(f32::to_bits);
        assert_eq!(got, &lanes, "{what}: RT{rt} (column {col}, plane {plane}) reads r{reg}\n--- vs\n{vs}--- fs\n{fs}");
    }
}

/// The family's cases, vertex variant: the statement in the vertex shader,
/// a flat matrix varying, four `uvecN` outputs at locations 0-3.
#[test]
fn executor_vertex_variant_four_column_results() {
    on_gc7000(|| {
        for case in &CASES {
            for p in ["lowp", "mediump", "highp"] {
                execute(case, p, true);
            }
        }
    });
}

/// The family's cases, fragment variant: flat matrix and vector inputs, the
/// statement in the fragment shader, four `uvecN` outputs at locations 0-3.
#[test]
fn executor_fragment_variant_four_column_results() {
    on_gc7000(|| {
        for case in &CASES {
            for p in ["lowp", "mediump", "highp"] {
                execute(case, p, false);
            }
        }
    });
}
