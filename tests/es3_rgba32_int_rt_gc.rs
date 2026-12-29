// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): RGBA32I and RGBA32UI colour targets are
//! drawn, cleared and read back through the two-plane path (issue #24, item
//! fix-gc-rgba32-int-target; docs/notes/gc-128bit-render-targets.md).
//!
//! The pixel engine has no 128-bit format. Each such attachment is two
//! 64-bit `G32R32F` hardware targets, its R,G plane and its B,A plane, in one
//! 4x4-tiled shadow (`vivante::wide_target`), with the fragment shader's
//! colour output split into two stores (`shaderc::rt_planes_variant`, the B,A
//! half to companion output 4 + k) and the clear quad drawn in two passes,
//! (R,G,B,A) into the R,G planes and (B,A,B,A) into the B,A planes
//! (`GcDraw::clear_planes`). When the kick retires the
//! shadow's planes are joined back into the 16-byte pixels of the storage,
//! which glReadPixels reads.
//!
//! The GPU here is a stand-in OSAL that executes every submitted draw: at each
//! DRAW of a stream it takes the state the stream has written so far, runs
//! the fragment program at PS_INST_ADDR in the lane-faithful interpreter of
//! `tests/common` (its constant file from the stream's uniform writes, r0 the
//! pixel's gl_FragCoord), and stores, for each hardware target RT_COUNT
//! enables, the lanes of the register PS_OUTPUT_REG(2) names into the address,
//! stride and format the PE state gives (G32R32F: lanes x,y, 8 bytes; R32F:
//! lane x, 4 bytes), 4x4-tiled, under the target's channel mask. Nothing of
//! the back end's own layout is borrowed: a wrong plane address, stride,
//! output register, colour mask or join shows as a wrong value read back.
//!
//! The values are chosen so that every bit of every 32-bit channel matters:
//! words with the top bit set, all ones, above 2^24, and distinct in R, G, B
//! and A, so that a path keeping 16 or 24 bits, swapping the planes or
//! storing R,G twice reads back wrong. What the board's PE stores is the X2
//! rerun's to show (dEQP-GLES3 fragment_out and fbo images).
//!
//! Beyond a 2D level 0 (rc1-int-color-rt's fbo.color.tex2darray, tex3d and
//! texcube, fbo.render.resize and recreate_color, fbo.invalidate.format):
//! every layer of a 2D array and a 3D texture and every cube face drawn and
//! read back on its own; a renderbuffer given new storage at a new size, and
//! a new renderbuffer in its place, beside DEPTH24_STENCIL8; a draw after
//! glInvalidateFramebuffer. The blits (fbo.blit.conversion) and the shader
//! executor's outputs are tests/es3_rgba32_int_draw_blit_gc.rs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_rgba32_int_rt_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run, Run};
use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::vivante::backend::{GC_INTEGER_RT_FORMATS, GC_INT_RT_PLANES};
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
/// 64x64 context, owned tiled storage on, and draws covering `w` x `h`.
fn on_gc7000(w: u32, h: u32, case: impl FnOnce()) {
    on_gc7000_owned(true, w, h, case)
}

/// [`on_gc7000`] with owned tiled storage (`vivante::owned::set_enabled`)
/// on or off.
fn on_gc7000_owned(owned: bool, w: u32, h: u32, case: impl FnOnce()) {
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
        /* owned tiled storage, before any texture has storage */
        yakogl::vivante::owned::set_enabled(owned);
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

fn renderbuffer(internal: GLenum, w: u32, h: u32) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage(0x{internal:x}, {w}x{h})");
    rb
}

fn texture(internal: GLenum, format: GLenum, ty: GLenum, w: u32, h: u32) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w as GLsizei, h as GLsizei, 0, format, ty, core::ptr::null());
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexImage2D(0x{internal:x}, {w}x{h})");
    t
}

/// A colour attachment: a renderbuffer or a texture's level 0.
#[derive(Clone, Copy)]
enum Att {
    Rb(GLuint),
    Tex(GLuint),
}

/// A complete framebuffer with `atts` at colour attachments 0.., every one
/// a draw buffer.
fn framebuffer(atts: &[Att]) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, a) in atts.iter().enumerate() {
            let at = GL_COLOR_ATTACHMENT0 + i as u32;
            match *a {
                Att::Rb(rb) => glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb),
                Att::Tex(t) => glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, t, 0),
            }
        }
        let bufs: Vec<GLenum> = (0..atts.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(
            glCheckFramebufferStatus(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_COMPLETE,
            "RGBA32I/UI is colour-renderable"
        );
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
/// 32-bit words (GL_RGBA_INTEGER, GL_INT or GL_UNSIGNED_INT by `signed`).
fn read(i: u32, w: u32, h: u32, signed: bool) -> Vec<[u32; 4]> {
    let mut px = vec![[0u32; 4]; (w * h) as usize];
    // SAFETY: plain GL calls; `px` holds w * h pixels of 16 bytes.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + i);
        let ty = if signed { GL_INT } else { GL_UNSIGNED_INT };
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA_INTEGER, ty, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels of attachment {i}");
    px
}

fn uniform4ui(prog: GLuint, name: &str, v: [u32; 4]) {
    let n = CString::new(name).unwrap();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(prog);
        glUniform4ui(glGetUniformLocation(prog, n.as_ptr()), v[0], v[1], v[2], v[3]);
    }
    assert_eq!(err(), GL_NO_ERROR, "glUniform4ui({name})");
}

fn uniform4i(prog: GLuint, name: &str, v: [i32; 4]) {
    let n = CString::new(name).unwrap();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(prog);
        glUniform4i(glGetUniformLocation(prog, n.as_ptr()), v[0], v[1], v[2], v[3]);
    }
    assert_eq!(err(), GL_NO_ERROR, "glUniform4i({name})");
}

/// The model ran without a fault, and the draws it ran so far.
fn runs() -> Vec<Vec<(u32, u32, u32)>> {
    with_platform(|p| {
        assert!(p.faults.is_empty(), "the stand-in GPU: {:?}", p.faults);
        p.runs.clone()
    })
}

/// Every pixel of `got` is `want(x, y)`.
fn check(what: &str, got: &[[u32; 4]], w: u32, want: impl Fn(u32, u32) -> [u32; 4]) {
    for (i, px) in got.iter().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let e = want(x, y);
        assert_eq!(*px, e, "{what}: pixel ({x}, {y}) read {px:08x?}, want {e:08x?}");
    }
}

/* ---- the cases ------------------------------------------------------------- */

/// Not tile-aligned on either axis: the shadow pads to 16 x 8.
const W: u32 = 13;
const H: u32 = 7;

/// An unsigned colour whose every bit matters: R and B with the top bit, G
/// all ones, A above 2^24 and not a float's integer.
const U: [u32; 4] = [0x8000_0001, 0xffff_ffff, 0xdead_beef, 0x0100_0001];
/// A second one, every channel different from [`U`]'s.
const U2: [u32; 4] = [0x7fff_fffe, 0x1234_5678, 0x0000_0000, 0xfedc_ba98];

const FS_U: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp uvec4 u_c;\nlayout(location = 0) out highp uvec4 o;\nvoid main() { o = u_c; }\n";

const FS_I: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp ivec4 u_c;\nlayout(location = 0) out highp ivec4 o;\nvoid main() { o = u_c; }\n";

/// The precondition: both formats are drawable on this back end, and drawn
/// as planes.
#[test]
fn rgba32_int_targets_are_drawable() {
    for f in [GLES_SURF_RGBA32I, GLES_SURF_RGBA32UI] {
        let bit = 1u32 << (f - GLES_SURF_INT_FIRST);
        assert_ne!(GC_INTEGER_RT_FORMATS & bit, 0, "surface {f} is drawn");
        assert_ne!(GC_INT_RT_PLANES & bit, 0, "surface {f} is drawn as two planes");
        assert!(rt_format_drawable(f), "the GL core lets surface {f} be drawn");
    }
}

/// One RGBA32UI renderbuffer: drawn, read back bit for bit; the draw is two
/// G32R32F targets, both planes stored.
#[test]
fn rgba32ui_renderbuffer_draw_reads_back_exact() {
    on_gc7000(W, H, || {
        let _fb = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H))]);
        let prog = program(FS_U);
        uniform4ui(prog, "u_c", U);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw is taken");
        let r = runs();
        let last = r.last().expect("the draw reached the GPU");
        assert_eq!(last.len(), 2, "two hardware targets: {last:?}");
        assert!(last.iter().all(|&(_, f, m)| f == GC_PE_FORMAT_G32R32F && m == 3), "{last:?}");
        check("RGBA32UI", &read(0, W, H, false), W, |_, _| U);
    });
}

/// One RGBA32I texture: negative values and values past 2^24 kept.
#[test]
fn rgba32i_texture_draw_reads_back_exact() {
    let v: [i32; 4] = [i32::MIN, -2, 0x0100_0001, -0x1234_5679];
    on_gc7000(W, H, || {
        let t = texture(GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, W, H);
        let _fb = framebuffer(&[Att::Tex(t)]);
        let prog = program(FS_I);
        uniform4i(prog, "u_c", v);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw is taken");
        let _ = runs();
        check("RGBA32I", &read(0, W, H, true), W, |_, _| v.map(|c| c as u32));
    });
}

/// glClearBufferuiv / glClearBufferiv: the clear quad writes R,G into the
/// first plane and B,A into the second.
#[test]
fn rgba32_clear_buffer_reads_back_exact() {
    let v: [i32; 4] = [-1, i32::MAX, -0x0100_0001, 0x5a5a_a5a5];
    on_gc7000(W, H, || {
        let _fb = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H)), Att::Rb(renderbuffer(GL_RGBA32I, W, H))]);
        // SAFETY: plain GL calls; four words each.
        unsafe {
            glClearBufferuiv(GL_COLOR, 0, U2.as_ptr());
            glClearBufferiv(GL_COLOR, 1, v.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "the clears are taken");
            glFinish();
        }
        let _ = runs();
        check("RGBA32UI cleared", &read(0, W, H, false), W, |_, _| U2);
        check("RGBA32I cleared", &read(1, W, H, true), W, |_, _| v.map(|c| c as u32));
    });
}

/// A draw with glColorMask(R, B) over a drawn target: G and A, one word of
/// each plane, keep what the first draw stored.
#[test]
fn rgba32ui_colour_mask_splits_over_the_planes() {
    on_gc7000(W, H, || {
        let _fb = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H))]);
        let prog = program(FS_U);
        uniform4ui(prog, "u_c", U);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR);
        uniform4ui(prog, "u_c", U2);
        // SAFETY: plain GL calls.
        unsafe { glColorMask(1, 0, 1, 0) };
        assert_eq!(draw(prog, W, H), GL_NO_ERROR);
        // SAFETY: plain GL calls.
        unsafe { glColorMask(1, 1, 1, 1) };
        let r = runs();
        let last = r.last().unwrap();
        assert_eq!(last.iter().map(|t| t.2).collect::<Vec<_>>(), [1, 1], "each plane takes its R");
        check("RGBA32UI masked", &read(0, W, H, false), W, |_, _| [U2[0], U[1], U2[2], U[3]]);
    });
}

/// RGBA32I, R32UI and RGBA32UI in draw buffers 0, 1, 2: five hardware
/// targets (the two B,A planes after the three attachments, PS_OUTPUT_REG2
/// for the fifth), each attachment read back on its own. Owned storage off:
/// the texture is the GL core's linear storage and renders through its
/// shadow, as the renderbuffers do.
#[test]
fn rgba32_beside_a_32_bit_target_in_three_draw_buffers() {
    rgba32_in_three_draw_buffers(false);
}

/// [`rgba32_beside_a_32_bit_target_in_three_draw_buffers`] with owned
/// storage on: the RGBA32UI texture is an owned level, and both its planes
/// render in place, the B,A plane at the level's second plane, beside the
/// renderbuffers' shadows (`owned_mrt`, item owned-mrt128 of issue #24).
#[test]
fn rgba32_owned_beside_a_32_bit_target_in_three_draw_buffers() {
    rgba32_in_three_draw_buffers(true);
}

fn rgba32_in_three_draw_buffers(owned: bool) {
    let i0: [i32; 4] = [-7, i32::MIN + 3, 0x0100_0003, -0x0f0f_0f0f];
    let fs = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
        uniform highp ivec4 u_i;\nuniform highp uvec4 u_u;\nuniform highp uint u_s;\n\
        layout(location = 0) out highp ivec4 o0;\nlayout(location = 1) out highp uvec4 o1;\n\
        layout(location = 2) out highp uvec4 o2;\n\
        void main() { o0 = u_i; o1 = uvec4(u_s, 0u, 0u, 1u); o2 = u_u; }\n";
    on_gc7000_owned(owned, W, H, || {
        let _fb = framebuffer(&[
            Att::Rb(renderbuffer(GL_RGBA32I, W, H)),
            Att::Rb(renderbuffer(GL_R32UI, W, H)),
            Att::Tex(texture(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, W, H)),
        ]);
        let prog = program(fs);
        uniform4i(prog, "u_i", i0);
        uniform4ui(prog, "u_u", U);
        let n = CString::new("u_s").unwrap();
        // SAFETY: plain GL calls.
        unsafe { glUniform1ui(glGetUniformLocation(prog, n.as_ptr()), 0xc001_d00d) };
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw is taken");
        let r = runs();
        let last = r.last().unwrap();
        assert_eq!(
            last.iter().map(|t| t.1).collect::<Vec<_>>(),
            [GC_PE_FORMAT_G32R32F, GC_PE_FORMAT_R32F, GC_PE_FORMAT_G32R32F, GC_PE_FORMAT_G32R32F, GC_PE_FORMAT_G32R32F],
            "RT0..4: plane, R32, plane, and the two B,A planes"
        );
        check("RGBA32I in buffer 0", &read(0, W, H, true), W, |_, _| i0.map(|c| c as u32));
        check("R32UI in buffer 1", &read(1, W, H, false), W, |_, _| [0xc001_d00d, 0, 0, 1]);
        check("RGBA32UI in buffer 2", &read(2, W, H, false), W, |_, _| U);
    });
}

/* ---- attachments past a 2D level 0 (fbo.color.tex2darray / tex3d / texcube,
 * fbo.render.resize / recreate_color, fbo.invalidate.format) ------------- */

/// A `target` texture of `layers` layers (or six faces), RGBA32UI, no
/// pixels; level 0 only.
fn layered_texture(target: GLenum, w: u32, h: u32, layers: u32) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        let (fw, fh) = (w as GLsizei, h as GLsizei);
        let f = GL_RGBA32UI as GLint;
        match target {
            GL_TEXTURE_CUBE_MAP => {
                for face in 0..6 {
                    glTexImage2D(
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                        0,
                        f,
                        fw,
                        fh,
                        0,
                        GL_RGBA_INTEGER,
                        GL_UNSIGNED_INT,
                        core::ptr::null(),
                    );
                }
            }
            _ => glTexImage3D(
                target,
                0,
                f,
                fw,
                fh,
                layers as GLsizei,
                0,
                GL_RGBA_INTEGER,
                GL_UNSIGNED_INT,
                core::ptr::null(),
            ),
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "texture 0x{target:x}, {w}x{h}x{layers}");
    t
}

/// The bound framebuffer is complete with attachment 0 its only draw buffer.
fn complete_single() {
    // SAFETY: plain GL calls.
    unsafe {
        let b = GL_COLOR_ATTACHMENT0;
        glDrawBuffers(1, &b);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "complete");
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
}

/// Each layer of a 2D array and of a 3D texture, and each cube face, drawn
/// with its own colour and read back exactly; the layers drawn first keep
/// their words (a plane written to the wrong layer shows).
#[test]
fn rgba32ui_layers_and_faces_read_back_exact() {
    let colour = |k: u32| [U[0] ^ k, U[1].wrapping_sub(k), U[2].rotate_left(k), U[3] + (k << 24)];
    for target in [GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D, GL_TEXTURE_CUBE_MAP] {
        /* a cube face is square */
        let (cube, h) = (target == GL_TEXTURE_CUBE_MAP, H);
        let (w, n) = if cube { (h, 6) } else { (W, 3) };
        on_gc7000(w, h, || {
            let t = layered_texture(target, w, h, n);
            let prog = program(FS_U);
            let mut fb = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
            }
            let attach = |k: u32| {
                // SAFETY: plain GL calls on the texture made above.
                unsafe {
                    if target == GL_TEXTURE_CUBE_MAP {
                        glFramebufferTexture2D(
                            GL_FRAMEBUFFER,
                            GL_COLOR_ATTACHMENT0,
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + k,
                            t,
                            0,
                        );
                    } else {
                        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, k as GLint);
                    }
                }
                complete_single();
            };
            for k in 0..n {
                attach(k);
                uniform4ui(prog, "u_c", colour(k));
                assert_eq!(draw(prog, w, h), GL_NO_ERROR, "the draw into layer {k} is taken");
            }
            let _ = runs();
            for k in 0..n {
                attach(k);
                check(&format!("0x{target:x} layer {k}"), &read(0, w, h, false), w, |_, _| colour(k));
            }
        });
    }
}

/// The stand-in GPU's draws cover `w` x `h` from here on: it runs every
/// pixel of its area and clips to nothing, so the area is the viewport.
fn set_area(w: u32, h: u32) {
    with_platform(|p| p.area = (w, h));
}

/// glRenderbufferStorage again at a new size (fbo.render.resize): the next
/// draw covers the new size and reads back exactly; then a new renderbuffer
/// in the old one's place (recreate_color), beside DEPTH24_STENCIL8.
#[test]
fn rgba32_resize_and_recreate_read_back_exact() {
    let (w2, h2) = (21u32, 11u32);
    on_gc7000(W, H, || {
        let rb = renderbuffer(GL_RGBA32UI, W, H);
        let ds = renderbuffer(GL_DEPTH24_STENCIL8, W, H);
        let _fb = framebuffer(&[Att::Rb(rb)]);
        // SAFETY: plain GL calls.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds) };
        let prog = program(FS_U);
        uniform4ui(prog, "u_c", U);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the first draw is taken");
        check("RGBA32UI before resize", &read(0, W, H, false), W, |_, _| U);
        // SAFETY: plain GL calls.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA32UI, w2 as GLsizei, h2 as GLsizei);
            glBindRenderbuffer(GL_RENDERBUFFER, ds);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, w2 as GLsizei, h2 as GLsizei);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "complete after resize");
        }
        uniform4ui(prog, "u_c", U2);
        set_area(w2, h2);
        assert_eq!(draw(prog, w2, h2), GL_NO_ERROR, "the draw after resize is taken");
        check("RGBA32UI after resize", &read(0, w2, h2, false), w2, |_, _| U2);
        /* recreate: a fresh RGBA32I renderbuffer in attachment 0 */
        let v: [i32; 4] = [-3, i32::MAX, i32::MIN + 1, 0x0200_0005];
        let rb2 = renderbuffer(GL_RGBA32I, w2, h2);
        // SAFETY: plain GL calls.
        unsafe {
            glDeleteRenderbuffers(1, &rb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb2);
        }
        complete_single();
        let pi = program(FS_I);
        uniform4i(pi, "u_c", v);
        assert_eq!(draw(pi, w2, h2), GL_NO_ERROR, "the draw into the new renderbuffer is taken");
        let _ = runs();
        check("RGBA32I recreated", &read(0, w2, h2, true), w2, |_, _| v.map(|c| c as u32));
    });
}

/// glInvalidateFramebuffer of an RGBA32 attachment (fbo.invalidate.format)
/// is taken, and a draw after it reads back exactly.
#[test]
fn rgba32_invalidate_then_draw_reads_back_exact() {
    on_gc7000(W, H, || {
        let _fb = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H))]);
        let prog = program(FS_U);
        uniform4ui(prog, "u_c", U);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR);
        // SAFETY: plain GL calls.
        unsafe {
            let a = GL_COLOR_ATTACHMENT0;
            glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, &a);
            assert_eq!(glGetError(), GL_NO_ERROR, "glInvalidateFramebuffer is taken");
            glClearBufferuiv(GL_COLOR, 0, U2.as_ptr());
            glFinish();
        }
        uniform4ui(prog, "u_c", U);
        // SAFETY: plain GL calls.
        unsafe { glColorMask(0, 1, 0, 1) };
        assert_eq!(draw(prog, W, H), GL_NO_ERROR);
        // SAFETY: plain GL calls.
        unsafe { glColorMask(1, 1, 1, 1) };
        let _ = runs();
        check("RGBA32UI after invalidate", &read(0, W, H, false), W, |_, _| [U2[0], U[1], U2[2], U[3]]);
    });
}
