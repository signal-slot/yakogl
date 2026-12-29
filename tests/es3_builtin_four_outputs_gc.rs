// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the draws of dEQP's shader executor for
//! a four-column matrix result, drawn and read back bit for bit (issue #24).
//! These cases failed while the GC7000 build had three draw buffers; it has
//! four since a00c5fb9f.
//!
//! dEQP's `FragmentOutExecutor` (glsShaderExecUtil.cpp) stores a float
//! result as its bits (`useIntOutputs`): a matrix output becomes one
//! `layout(location = base + c) out highp uvecR` per column `c`, written
//! with `floatBitsToUint`, each into a 32-bit unsigned integer colour
//! target of R rows (`getRenderbufferFormatForOutput`: RG32UI for two rows,
//! RGBA32UI for three and four). The mat4x2, mat4x3 and mat4 results of
//! `transpose`, `outerProduct` and `matrixCompMult` therefore need draw
//! buffers 0-3: four RG32UI targets (four 64-bit tiled shadows,
//! `vivante::wide_target`), or four RGBA32UI ones, each two 64-bit planes,
//! eight hardware targets with the B,A planes at companion outputs 4-7
//! (`backend::hw_target_list`, docs/notes/gc-128bit-render-targets.md).
//! tests/es3_draw_buffers4_gc.rs pins that locations 0-3 link and program
//! four targets; this file pins that such a draw stores every word.
//!
//! The GPU here is the stand-in of tests/es3_rgba32_int_rt_gc.rs: at each
//! DRAW it runs the fragment program at PS_INST_ADDR in the lane-faithful
//! interpreter of `tests/common` and stores, for every hardware target
//! RT_COUNT enables, the register PS_OUTPUT_REG(2) names into the address,
//! stride and format the PE state gives, 4x4-tiled. A wrong plane, output
//! register or companion shows as a wrong word read back. dEQP feeds the
//! inputs through flat varyings and draws points; here they are uniforms
//! and the draw is one quad, which the interpreter cannot tell apart for
//! the fragment stage. What the board's PE stores is the X2 rerun's to show.
//!
//! The inputs are floats whose products are exact, so the expected bits
//! are computed on the host; every column and row differs, so a swapped
//! column, plane or target reads back wrong.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_builtin_four_outputs_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;
use common::{run, Run};
use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;
/// The online compiler's store and the back end are process-global.
static STORE: Mutex<()> = Mutex::new(());
/* ---- the stand-in OSAL: host memory and a GPU that runs the draws ------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// The size of the render area the draws cover (the test's target).
    area: (u32, u32),
    /// Per draw run: the hardware targets it stored, `(rt, format, mask)`.
    runs: Vec<Vec<(u32, u32, u32)>>,
    /// What the model could not do.
    faults: Vec<String>,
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

/// The bytes of the allocation holding `gpu`, and `gpu`'s offset in them.
fn bytes_at(p: &mut Platform, gpu: u64) -> Option<(&mut [u8], usize)> {
    let (base, mem) = p.allocs.range_mut(..=gpu).next_back()?;
    let off = (gpu - *base) as usize;
    // SAFETY: the allocation is `mem.len() * 8` bytes.
    let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
    (off < bytes.len()).then_some((bytes, off))
}

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at
/// `bpp` bytes a pixel, written from the hardware's layout.
fn tiled_byte(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * bpp as usize
}

/// Run the draw the state `s` describes over `p.area`.
fn run_draw(p: &mut Platform) {
    let s = p.state.clone();
    let get = |r: u32| s.get(&r).copied();
    let (Some(code_at), Some(n)) = (get(GC_PS_INST_ADDR), get(GC_PS_HALTI5_RANGE_HIGH)) else {
        p.faults.push("a draw with no fragment program".into());
        return;
    };
    let mut code = Vec::new();
    for i in 0..n as u64 {
        let Some((bytes, off)) = bytes_at(p, u64::from(code_at) + 16 * i) else {
            p.faults.push("the fragment program is not in memory".into());
            return;
        };
        let w: [u32; 4] =
            core::array::from_fn(|k| u32::from_le_bytes(bytes[off + 4 * k..off + 4 * k + 4].try_into().unwrap()));
        match decode_instr(&w) {
            Ok(ins) => code.push(ins),
            Err(_) => {
                p.faults.push(format!("an instruction that does not decode: {w:08x?}"));
                return;
            }
        }
    }
    /* the fragment stage's constant file: PS_UNIFORM_BASE registers into the
     * shared window, four dwords a register */
    let base = GC_SH_HALTI5_UNIFORMS_PS + get(GC_PS_UNIFORM_BASE).unwrap_or(0) * 16;
    let consts: Vec<[u32; 4]> =
        (0..64u32).map(|i| core::array::from_fn(|l| get(base + 16 * i + 4 * l as u32).unwrap_or(0))).collect();
    let count = ((get(GC_PS_CONTROL).unwrap_or(0) >> 8) & 7) + 1;
    let out_reg = [get(GC_PS_OUTPUT_REG).unwrap_or(0), get(GC_PS_OUTPUT_REG2).unwrap_or(0)];
    let mut targets = Vec::new();
    for rt in 0..count {
        let reg = (out_reg[rt as usize / 4] >> (8 * (rt % 4))) & 0x7f;
        let (addr, stride, format, mask) = if rt == 0 {
            let f = get(GC_PE_COLOR_FORMAT).unwrap_or(0);
            (get(pe_pipe_color_addr(0)), get(GC_PE_COLOR_STRIDE), (f >> 24) & 0x7f, (f >> 8) & 0xf)
        } else {
            let c = get(pe_rt_config_8(rt)).unwrap_or(0);
            let m = get(pe_halti5_rt_colormask(rt)).unwrap_or(0);
            (get(pe_rt_addr_8_pipe(rt, 0)), Some(c & 0xffff), (c >> 20) & 0x3f, (m >> 4) & 0xf)
        };
        let bpp = match format {
            GC_PE_FORMAT_G32R32F => 8,
            GC_PE_FORMAT_R32F => 4,
            f => {
                p.faults.push(format!("RT{rt}: PE format {f:#x}, not modelled"));
                return;
            }
        };
        let (Some(addr), Some(stride)) = (addr, stride) else {
            p.faults.push(format!("RT{rt}: no address or stride"));
            return;
        };
        targets.push((rt, reg, u64::from(addr), stride, bpp, format, mask));
    }
    let (w, h) = p.area;
    for y in 0..h {
        for x in 0..w {
            let mut init = vec![[0u32; 4]; 128];
            init[0] = [x as f32 + 0.5, y as f32 + 0.5, 0.5, 1.0].map(f32::to_bits);
            let regs = match run(&code, &init, &consts) {
                Run::Done { regs, killed: false } => regs,
                Run::Done { .. } => continue,
                Run::Unsupported(why) => {
                    p.faults.push(format!("the interpreter cannot run the program: {why}"));
                    return;
                }
            };
            for &(_, reg, addr, stride, bpp, _, mask) in &targets {
                let v = regs[reg as usize];
                let Some((bytes, off)) = bytes_at(p, addr) else { continue };
                let at = off + tiled_byte(x, y, stride / bpp, bpp);
                for lane in 0..(bpp / 4) as usize {
                    if mask & (1 << lane) != 0 {
                        bytes[at + 4 * lane..at + 4 * lane + 4].copy_from_slice(&v[lane].to_le_bytes());
                    }
                }
            }
        }
    }
    p.runs.push(targets.iter().map(|&(rt, _, _, _, _, f, m)| (rt, f, m)).collect());
}

/// Walk one stream: every LOAD_STATE into the state, every DRAW run.
fn execute(p: &mut Platform, words: &[u32]) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    p.state.insert(base + 4 * k as u32, v);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                run_draw(p);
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
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        execute(p, &words);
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, a fresh
/// 64x64 context and draws covering `w` x `h`. Owned tiled storage stays
/// off, as in the product build (nothing outside the tests turns it on).
fn on_gc7000(w: u32, h: u32, case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.state.clear();
        p.area = (w, h);
        p.runs.clear();
        p.faults.clear();
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        yakogl::vivante::owned::set_enabled(false);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
        yakogl::vivante::owned::set_enabled(false);
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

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
        assert_eq!(ok, 1, "outputs at locations 0-3 link");
        p
    }
}

/// A complete framebuffer of four `internal` renderbuffers at colour
/// attachments 0-3, every one a draw buffer (the executor's framebuffer).
fn framebuffer4(internal: GLenum, w: u32, h: u32) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for i in 0..4 {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, internal, w as GLsizei, h as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_RENDERBUFFER, rb);
        }
        let bufs: [GLenum; 4] = core::array::from_fn(|i| GL_COLOR_ATTACHMENT0 + i as u32);
        glDrawBuffers(4, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "four 0x{internal:x} targets");
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
    fb
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Draw the quad over `w` x `h` with program `prog` (its uniforms already
/// set), then glFinish; the draw's GL error.
fn draw(prog: GLuint, w: u32, h: u32) -> GLenum {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        e
    }
}

/// Colour attachment `i` of the bound framebuffer, `w` x `h` pixels of four
/// 32-bit words (GL_RGBA_INTEGER, GL_UNSIGNED_INT).
fn read(i: u32, w: u32, h: u32) -> Vec<[u32; 4]> {
    let mut px = vec![[0u32; 4]; (w * h) as usize];
    // SAFETY: plain GL calls; `px` holds w * h pixels of 16 bytes.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + i);
        glReadPixels(
            0,
            0,
            w as GLsizei,
            h as GLsizei,
            GL_RGBA_INTEGER,
            GL_UNSIGNED_INT,
            px.as_mut_ptr() as *mut c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels of attachment {i}");
    px
}

/// Set float uniform `name` of `prog`: `v` column-major, by its length a
/// vec2 / vec3 / vec4 or a matN / matCxR (`cols`).
fn uniform(prog: GLuint, name: &str, cols: usize, v: &[f32]) {
    let n = CString::new(name).unwrap();
    // SAFETY: plain GL calls; `v` holds the uniform's floats.
    unsafe {
        glUseProgram(prog);
        let l = glGetUniformLocation(prog, n.as_ptr());
        assert!(l >= 0, "uniform {name}");
        match (cols, v.len()) {
            (1, 2) => glUniform2fv(l, 1, v.as_ptr()),
            (1, 3) => glUniform3fv(l, 1, v.as_ptr()),
            (1, 4) => glUniform4fv(l, 1, v.as_ptr()),
            (2, 8) => glUniformMatrix2x4fv(l, 1, 0, v.as_ptr()),
            (3, 12) => glUniformMatrix3x4fv(l, 1, 0, v.as_ptr()),
            (4, 16) => glUniformMatrix4fv(l, 1, 0, v.as_ptr()),
            s => panic!("uniform shape {s:?}"),
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "glUniform({name})");
}

/// The model ran without a fault, and the draws it ran so far.
fn runs() -> Vec<Vec<(u32, u32, u32)>> {
    with_platform(|p| {
        assert!(p.faults.is_empty(), "the stand-in GPU: {:?}", p.faults);
        p.runs.clone()
    })
}

/* ---- the cases ------------------------------------------------------------- */

/// Not tile-aligned on either axis: the shadows pad to 16 x 8.
const W: u32 = 13;
const H: u32 = 7;

/// The executor's fragment shader for a result of `cols` columns of `rows`
/// rows computed by `expr` from the declared uniforms `decl`: one
/// `highp uvecR` output per column at locations 0-3, the column's bits.
fn executor_fs(decl: &str, ty: &str, rows: usize, expr: &str) -> String {
    let mut s = format!("#version 300 es\nprecision highp float;\nprecision highp int;\n{decl}\n");
    for c in 0..4 {
        s += &format!("layout(location = {c}) out highp uvec{rows} o_out_{c};\n");
    }
    s += &format!("void main() {{\n    {ty} out0 = {expr};\n");
    for c in 0..4 {
        s += &format!("    o_out_{c} = floatBitsToUint(out0[{c}]);\n");
    }
    s + "}\n"
}

/// Draw `fs` into four `internal` targets and read every one back: column
/// `c` of `want` (column-major, `rows` a column) in the first `rows` words
/// of every pixel of attachment `c`. The hardware targets the draw stored
/// are `hw`, in order.
fn draw_and_check(internal: GLenum, fs: &str, set: impl FnOnce(GLuint), rows: usize, want: &[f32], hw: &[u32]) {
    on_gc7000(W, H, || {
        let _fb = framebuffer4(internal, W, H);
        let prog = program(fs);
        set(prog);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw is taken");
        let r = runs();
        let last = r.last().expect("the draw reached the GPU");
        assert_eq!(last.iter().map(|t| t.1).collect::<Vec<_>>(), hw, "the hardware targets: {last:?}");
        for c in 0..4 {
            let col: Vec<u32> = want[c * rows..(c + 1) * rows].iter().map(|f| f.to_bits()).collect();
            for (i, px) in read(c as u32, W, H).iter().enumerate() {
                let (x, y) = (i as u32 % W, i as u32 / W);
                assert_eq!(&px[..rows], &col[..], "column {c}: pixel ({x}, {y}) read {px:08x?}, want {col:08x?}");
            }
        }
    });
}

/// `m` (`cols` x `rows`, column-major) transposed, column-major.
fn transpose(m: &[f32], cols: usize, rows: usize) -> Vec<f32> {
    (0..rows).flat_map(|r| (0..cols).map(move |c| m[c * rows + r])).collect()
}

/// Distinct floats, every one different, with a sign, a fraction and an
/// exponent each: their bits differ in every byte from column to column.
fn values(n: usize, seed: f32) -> Vec<f32> {
    (0..n).map(|i| (seed + i as f32 * 1.25) * if i % 3 == 1 { -1.0 } else { 1.0 }).collect()
}

const G32R32: u32 = GC_PE_FORMAT_G32R32F;

/// transpose(mat2x4) is a mat4x2: four RG32UI targets, four 64-bit shadows.
#[test]
fn transpose_mat4x2_in_four_rg32ui_targets() {
    let m = values(8, 0.5);
    let fs = executor_fs("uniform highp mat2x4 u_m;", "mat4x2", 2, "transpose(u_m)");
    draw_and_check(GL_RG32UI, &fs, |p| uniform(p, "u_m", 2, &m), 2, &transpose(&m, 2, 4), &[G32R32; 4]);
}

/// transpose(mat3x4) is a mat4x3: uvec3 outputs into four RGBA32UI targets,
/// eight hardware planes.
#[test]
fn transpose_mat4x3_in_four_rgba32ui_targets() {
    let m = values(12, 3.75);
    let fs = executor_fs("uniform highp mat3x4 u_m;", "mat4x3", 3, "transpose(u_m)");
    draw_and_check(GL_RGBA32UI, &fs, |p| uniform(p, "u_m", 3, &m), 3, &transpose(&m, 3, 4), &[G32R32; 8]);
}

/// transpose(mat4): four uvec4 outputs, eight hardware planes, every word
/// of every plane read back.
#[test]
fn transpose_mat4_in_four_rgba32ui_targets() {
    let m = values(16, 1.5);
    let fs = executor_fs("uniform highp mat4 u_m;", "mat4", 4, "transpose(u_m)");
    draw_and_check(GL_RGBA32UI, &fs, |p| uniform(p, "u_m", 4, &m), 4, &transpose(&m, 4, 4), &[G32R32; 8]);
}

/// outerProduct(vec3, vec4) is a mat4x3: column c is a * b[c].
#[test]
fn outer_product_mat4x3_in_four_rgba32ui_targets() {
    let (a, b) = ([1.5f32, -2.25, 4.0], [0.5f32, -3.0, 2.5, 8.0]);
    let want: Vec<f32> = b.iter().flat_map(|&bc| a.iter().map(move |&ar| ar * bc)).collect();
    let fs = executor_fs("uniform highp vec3 u_a;\nuniform highp vec4 u_b;", "mat4x3", 3, "outerProduct(u_a, u_b)");
    draw_and_check(
        GL_RGBA32UI,
        &fs,
        |p| {
            uniform(p, "u_a", 1, &a);
            uniform(p, "u_b", 1, &b);
        },
        3,
        &want,
        &[G32R32; 8],
    );
}

/// matrixCompMult(mat4, mat4): the products are exact in binary32.
#[test]
fn matrix_comp_mult_mat4_in_four_rgba32ui_targets() {
    let (m, n) = (values(16, 0.75), values(16, -2.5));
    let want: Vec<f32> = m.iter().zip(&n).map(|(a, b)| a * b).collect();
    let fs = executor_fs("uniform highp mat4 u_m;\nuniform highp mat4 u_n;", "mat4", 4, "matrixCompMult(u_m, u_n)");
    draw_and_check(
        GL_RGBA32UI,
        &fs,
        |p| {
            uniform(p, "u_m", 4, &m);
            uniform(p, "u_n", 4, &n);
        },
        4,
        &want,
        &[G32R32; 8],
    );
}
