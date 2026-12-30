// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the dEQP-GLES3 `builtin_functions`
//! cases of family `gc-builtin-int64-mrt-beside` (`tools/cts/
//! x2-gles3-families/gc-builtin-int64-mrt-beside.txt`, issue #24), replayed
//! through the GL core as dEQP's shader executor issues them
//! (glsShaderExecUtil.cpp `FragmentOutExecutor::execute`).
//!
//! On ES the executor writes every float output, and every matrix column,
//! through `floatBitsToUint` into an integer renderbuffer of its own: a
//! two-component result is an RG32UI renderbuffer, 8 bytes a pixel
//! (`GC_INT_RT_64BPP`). `modf` on vec2 (two vec2 outputs), `inverse` of mat2
//! and the two-row matrices mat2 and mat3x2 of `matrixCompMult`,
//! `outerProduct` and `transpose` (two or three columns) so draw two or three
//! 64-bit integer targets at once: one point a value, `glDrawArrays`
//! (GL_POINTS), a framebuffer one row high and as wide as the value count.
//! Each output location is then read back by `glReadBuffer` +
//! `glReadPixels(GL_RGBA_INTEGER, GL_UNSIGNED_INT)`. On the X2 slices of
//! 5b091df8 every one of them failed with "Error in draw" at
//! glsShaderExecUtil.cpp:684: the back end refused the draw (-ENOTSUP,
//! GL_INVALID_OPERATION) because the GL core handed it a CPU view of
//! attachment 0 only.
//!
//! The hardware draws them with every target tiled
//! (docs/notes/gc-int64-mixed-targets.md), and every colour renderbuffer is
//! one owned TILED resource (`vivante::owned`). This file pins that the executor's framebuffers are complete,
//! that its point draws of both executors (the computation in the fragment
//! shader, or in the vertex shader with flat varyings to a passthrough
//! fragment shader) are taken without a GL error, reach the pixel engine
//! with every target tiled (SINGLE_BUFFER 2), render each target into its
//! own storage with no shadow, and that each location reads back without
//! error.
//! What the PE computes is the board's to show; the GPU here is a stand-in
//! OSAL that keeps every stream (as tests/es3_int64_mrt_gc.rs).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_int64_mrt_beside_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this one lock.
static STORE: Mutex<()> = Mutex::new(());

/// The value of `#define <name>` in driver/src/vivante/hw/state_3d.xml.h.
fn rnndb(name: &str) -> u32 {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/state_3d.xml.h");
    let text = std::fs::read_to_string(path).expect("the vendored rnndb header");
    let line = text
        .lines()
        .find(|l| l.split_whitespace().nth(1) == Some(name) && l.starts_with("#define"))
        .unwrap_or_else(|| panic!("{name} is in state_3d.xml.h"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/* ---- the stand-in OSAL: host memory and every stream ---------------------- */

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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 128x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(128, 64);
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
        /* leaked, not freed, as tests/es3_int_rt_mrt_gc.rs: an address a
         * static still names must stay memory */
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
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "did not compile:\n{text}");
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{vs}\n{fs}");
        p
    }
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// Bytes untiled out of shadows since init.
fn untiled() -> u64 {
    yakogl::vivante::wide_target::counts().1
}

/// SINGLE_BUFFER of the stream's PE_LOGIC_OP.
fn single_buffer(w: &[(u32, u32)]) -> u32 {
    let logic = last(w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
    let mask = rnndb("VIVS_PE_LOGIC_OP_SINGLE_BUFFER__MASK");
    (logic & mask) >> mask.trailing_zeros()
}

/* ---- the shader executor --------------------------------------------------- */

/// A GLSL type of an executor input or output: its name, its rows (the
/// components of a vector, the rows of a matrix) and its columns (1 for a
/// vector).
#[derive(Clone, Copy)]
struct Ty {
    name: &'static str,
    rows: u32,
    cols: u32,
}

const VEC2: Ty = Ty { name: "vec2", rows: 2, cols: 1 };
const VEC3: Ty = Ty { name: "vec3", rows: 3, cols: 1 };
const MAT2: Ty = Ty { name: "mat2", rows: 2, cols: 2 };
const MAT2X3: Ty = Ty { name: "mat2x3", rows: 3, cols: 2 };
const MAT3X2: Ty = Ty { name: "mat3x2", rows: 2, cols: 3 };

/// The executor's `uvecN` for an output of `rows` components.
fn uvec(rows: u32) -> &'static str {
    ["uint", "uvec2", "uvec3", "uvec4"][rows as usize - 1]
}

/// What one family case hands the executor: its inputs and outputs
/// (`in0`.., `out0`..), the operation, and where it runs.
struct Spec {
    name: &'static str,
    prec: &'static str,
    inputs: &'static [Ty],
    outputs: &'static [Ty],
    source: &'static str,
    vertex: bool,
    values: u32,
}

/// The fragment shader's output declarations and assignments, as
/// `generateFragShaderOutputDecl` and `generateFragShaderOutAssign` write
/// them with integer outputs: one `uvecN` location a vector output or a
/// matrix column, each value through `floatBitsToUint`.
fn frag_outputs(s: &Spec, value_prefix: &str) -> (String, String) {
    let (mut decl, mut assign) = (String::new(), String::new());
    let mut loc = 0;
    for (i, o) in s.outputs.iter().enumerate() {
        let u = uvec(o.rows);
        if o.cols == 1 {
            decl += &format!("layout(location = {loc}) out highp {u} o_out{i};\n");
            assign += &format!("    o_out{i} = floatBitsToUint({value_prefix}out{i});\n");
            loc += 1;
        } else {
            for c in 0..o.cols {
                decl += &format!("layout(location = {loc}) out highp {u} o_out{i}_{c};\n");
                assign += &format!("    o_out{i}_{c} = floatBitsToUint({value_prefix}out{i}[{c}]);\n");
                loc += 1;
            }
        }
    }
    (decl, assign)
}

/// The executor's vertex and fragment shaders for `s`: the fragment
/// executor (a passthrough vertex shader with flat inputs, the operation in
/// the fragment shader) or the vertex executor (the operation in the vertex
/// shader, flat results to a passthrough fragment shader).
fn sources(s: &Spec) -> (String, String) {
    let p = s.prec;
    let (out_decl, out_assign) = frag_outputs(s, if s.vertex { "vtx_out_" } else { "" });
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut fs = String::from("#version 300 es\n");
    for (i, t) in s.inputs.iter().enumerate() {
        vs += &format!("in {p} {} a_in{i};\n", t.name);
    }
    if s.vertex {
        for (i, t) in s.outputs.iter().enumerate() {
            vs += &format!("flat out {p} {} vtx_out_out{i};\n", t.name);
            fs += &format!("flat in {p} {} vtx_out_out{i};\n", t.name);
        }
        vs += "\nvoid main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
        for (i, t) in s.inputs.iter().enumerate() {
            vs += &format!("    {p} {} in{i} = a_in{i};\n", t.name);
        }
        for (i, t) in s.outputs.iter().enumerate() {
            vs += &format!("    {p} {} out{i};\n", t.name);
        }
        vs += &format!("    {}\n", s.source);
        for i in 0..s.outputs.len() {
            vs += &format!("    vtx_out_out{i} = out{i};\n");
        }
        vs += "}\n";
        fs += &format!("{out_decl}\nvoid main (void)\n{{\n{out_assign}}}\n");
    } else {
        for (i, t) in s.inputs.iter().enumerate() {
            vs += &format!("flat out {p} {} vtx_out_in{i};\n", t.name);
            fs += &format!("flat in {p} {} vtx_out_in{i};\n", t.name);
        }
        vs += "\nvoid main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
        for i in 0..s.inputs.len() {
            vs += &format!("    vtx_out_in{i} = a_in{i};\n");
        }
        vs += "}\n";
        fs += &out_decl;
        fs += "\nvoid main (void)\n{\n";
        for (i, t) in s.inputs.iter().enumerate() {
            fs += &format!("    {p} {} in{i} = vtx_out_in{i};\n", t.name);
        }
        for (i, t) in s.outputs.iter().enumerate() {
            fs += &format!("    {p} {} out{i};\n", t.name);
        }
        fs += &format!("    {}\n{out_assign}}}\n", s.source);
    }
    (vs, fs)
}

/// The GPU address of renderbuffer `rb`'s storage.
fn storage(rb: GLuint) -> u64 {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, rb).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem.gpu
}

/// The colour address the stream writes for hardware target `rt`.
fn target_addr(w: &[(u32, u32)], rt: u32) -> u64 {
    let reg = if rt == 0 { pe_pipe_color_addr(0) } else { pe_rt_addr_8_pipe(rt, 0) };
    u64::from(last(w, reg).expect("the target's address"))
}

/// Run `s` as `FragmentOutExecutor::execute` does, and check that the draw
/// is taken, reaches the PE with every target tiled, renders each into its own
/// storage, and that each location reads back without an error.
fn execute(s: &Spec) {
    let name = format!("{}_{}_{}", s.name, s.prec, if s.vertex { "vertex" } else { "fragment" });
    let (vs, fs) = sources(s);
    let locations: u32 = s.outputs.iter().map(|o| o.cols).sum();
    let (w, h) = (s.values, 1u32);
    on_gc7000(|| {
        let n = s.values as usize;
        /* 1px points at the pixel centres of a w x 1 framebuffer */
        let positions: Vec<f32> = (0..n).flat_map(|i| [-1.0 + 2.0 * ((i as f32 + 0.5) / w as f32), 0.0]).collect();
        let inputs: Vec<Vec<f32>> = s
            .inputs
            .iter()
            .map(|t| (0..n * (t.rows * t.cols) as usize).map(|k| 0.25 + (k % 13) as f32 * 0.5).collect())
            .collect();
        let kicks0;
        // SAFETY: plain GL calls; every pointer is a live Vec of this scope.
        unsafe {
            let prog = program(&vs, &fs);
            glUseProgram(prog);
            let pos = glGetAttribLocation(prog, c"a_position".as_ptr());
            assert!(pos >= 0, "{name}: a_position");
            glEnableVertexAttribArray(pos as GLuint);
            glVertexAttribPointer(pos as GLuint, 2, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
            for (i, t) in s.inputs.iter().enumerate() {
                let an = CString::new(format!("a_in{i}")).unwrap();
                let at = glGetAttribLocation(prog, an.as_ptr());
                assert!(at >= 0, "{name}: a_in{i}");
                let stride = (t.rows * t.cols * 4) as GLsizei;
                for c in 0..t.cols {
                    let l = at as GLuint + c;
                    glEnableVertexAttribArray(l);
                    let p = inputs[i].as_ptr().add((c * t.rows) as usize);
                    glVertexAttribPointer(l, t.rows as GLint, GL_FLOAT, 0, stride, p as *const c_void);
                }
            }
            let mut fb = 0;
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            let mut rbs = Vec::new();
            for l in 0..locations {
                let mut rb = 0;
                glGenRenderbuffers(1, &mut rb);
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RG32UI, w as GLsizei, h as GLsizei);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + l, GL_RENDERBUFFER, rb);
                rbs.push(rb);
            }
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            assert_eq!(err(), GL_NO_ERROR, "{name}: framebuffer set up");
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{name}: complete");
            let bufs: Vec<GLenum> = (0..locations).map(|l| GL_COLOR_ATTACHMENT0 + l).collect();
            glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
            assert_eq!(err(), GL_NO_ERROR, "{name}: glDrawBuffers");
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            kicks0 = with_platform(|p| p.kicks.len());
            let untiled0 = untiled();
            glDrawArrays(GL_POINTS, 0, n as GLsizei);
            let e = err();
            assert_ne!(e, GL_INVALID_OPERATION, "{name}: the draw is refused (the X2 'Error in draw')");
            assert_eq!(e, GL_NO_ERROR, "{name}: glDrawArrays");
            glFinish();
            let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
            assert!(
                ws.iter().any(|&(r, _)| r == GC_PE_COLOR_FORMAT || r == pe_pipe_color_addr(0)),
                "{name}: the draw reached the pixel engine"
            );
            assert_eq!(single_buffer(&ws), 2, "{name}: every target tiled");
            for (rt, &rb) in rbs.iter().enumerate() {
                assert_eq!(target_addr(&ws, rt as u32), storage(rb), "{name}: RT{rt} renders into its storage");
            }
            assert_eq!(untiled(), untiled0, "{name}: no shadow");
            /* the read back of each location, RGBA_INTEGER / UNSIGNED_INT */
            let mut px = vec![0xdead_beefu32; (w * h * 4) as usize];
            for l in 0..locations {
                glReadBuffer(GL_COLOR_ATTACHMENT0 + l);
                glReadPixels(
                    0,
                    0,
                    w as GLsizei,
                    h as GLsizei,
                    GL_RGBA_INTEGER,
                    GL_UNSIGNED_INT,
                    px.as_mut_ptr() as *mut c_void,
                );
                assert_eq!(err(), GL_NO_ERROR, "{name}: read back of location {l}");
                /* the stand-in GPU stores nothing: the storage is zero, and
                 * the B,A channels of an RG target read 0, 1 */
                assert!(px.chunks(4).all(|p| p == [0, 0, 0, 1]), "{name}: location {l} read back its storage");
            }
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
    });
}

/// Both executors and every precision dEQP runs `spec` at.
fn each(spec: Spec) {
    for vertex in [false, true] {
        for prec in ["lowp", "mediump", "highp"] {
            execute(&Spec { vertex, prec, ..spec });
        }
    }
}

/* ---- the family's cases ---------------------------------------------------- */

/// `common.modf.vec2_*`: two vec2 outputs, two RG32UI targets, 100 values
/// (es3fShaderCommonFunctionTests.cpp).
#[test]
fn modf_vec2_draws_two_rg32ui_targets() {
    each(Spec {
        name: "modf.vec2",
        prec: "",
        inputs: &[VEC2],
        outputs: &[VEC2, VEC2],
        source: "out0 = modf(in0, out1);",
        vertex: false,
        values: 100,
    });
}

/// `precision.matrixcompmult.*.mat2` and `.mat3x2`.
#[test]
fn matrixcompmult_two_row_matrices_draw() {
    for (n, t) in [("matrixcompmult.mat2", MAT2), ("matrixcompmult.mat3x2", MAT3X2)] {
        let ins: &'static [Ty] = if t.cols == 2 { &[MAT2, MAT2] } else { &[MAT3X2, MAT3X2] };
        let outs: &'static [Ty] = if t.cols == 2 { &[MAT2] } else { &[MAT3X2] };
        each(Spec {
            name: n,
            prec: "",
            inputs: ins,
            outputs: outs,
            source: "out0 = matrixCompMult(in0, in1);",
            vertex: false,
            values: 1024,
        });
    }
}

/// `precision.outerproduct.*.mat2` (vec2 x vec2) and `.mat3x2` (a vec2
/// column by a vec3 row).
#[test]
fn outerproduct_two_row_matrices_draw() {
    each(Spec {
        name: "outerproduct.mat2",
        prec: "",
        inputs: &[VEC2, VEC2],
        outputs: &[MAT2],
        source: "out0 = outerProduct(in0, in1);",
        vertex: false,
        values: 1024,
    });
    each(Spec {
        name: "outerproduct.mat3x2",
        prec: "",
        inputs: &[VEC2, VEC3],
        outputs: &[MAT3X2],
        source: "out0 = outerProduct(in0, in1);",
        vertex: false,
        values: 1024,
    });
}

/// `precision.transpose.*.mat2` and `.mat3x2` (of a mat2x3).
#[test]
fn transpose_two_row_matrices_draw() {
    each(Spec {
        name: "transpose.mat2",
        prec: "",
        inputs: &[MAT2],
        outputs: &[MAT2],
        source: "out0 = transpose(in0);",
        vertex: false,
        values: 1024,
    });
    each(Spec {
        name: "transpose.mat3x2",
        prec: "",
        inputs: &[MAT2X3],
        outputs: &[MAT3X2],
        source: "out0 = transpose(in0);",
        vertex: false,
        values: 1024,
    });
}

/// `precision.inverse.*.mat2`.
#[test]
fn inverse_mat2_draws_two_rg32ui_targets() {
    each(Spec {
        name: "inverse.mat2",
        prec: "",
        inputs: &[MAT2],
        outputs: &[MAT2],
        source: "out0 = inverse(in0);",
        vertex: false,
        values: 1024,
    });
}
