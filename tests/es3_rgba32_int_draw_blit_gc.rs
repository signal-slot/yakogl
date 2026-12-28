// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): RGBA32I and RGBA32UI colour targets
//! drawn by a shader whose every pixel differs, blitted to and from the
//! integer formats of dEQP-GLES3 fbo.blit.conversion, and attached in
//! framebuffers dEQP checks for completeness (issue #24, item
//! host-rgba32-int2 of plan #623; families gc-builtin-rgba32-int-target and
//! rc1-int-color-rt, docs/es3/int-rt-gc.md).
//!
//! `tests/es3_rgba32_int_rt_gc.rs` pins the two-plane path (two `G32R32F`
//! targets in a tiled shadow, `GC_INT_RT_PLANES`) with one value per draw.
//! This test asks what dEQP's cases ask of it beyond that:
//!
//! - **The shader executor's draw** (`glsShaderExecUtil.cpp`
//!   `FragmentOutExecutor`, `useIntOutputs`): an output of three or four
//!   components is written to an RGBA32UI/RGBA32I renderbuffer of its own,
//!   a float as its bits (`floatBitsToUint`), and read back with
//!   glReadPixels(GL_RGBA_INTEGER) word for word. Here every word of every
//!   pixel is a function of the pixel's position, so a plane stored at the
//!   wrong place, a swapped plane or a lost high bit reads back wrong.
//! - **glBlitFramebuffer** (`es3fFramebufferBlitTests.cpp`
//!   `BlitColorConversionCase`): to RGBA32I/UI from each integer format of
//!   rc1-int-color-rt's list and from them to each, with the reference's
//!   conversion (`sglr::ReferenceContext::blitFramebuffer` into
//!   `tcu::PixelBufferAccess::setPixel(IVec4)`): a value is kept, saturated
//!   to the destination channel's width; a channel the source lacks reads
//!   0 (alpha 1). The blit is the GL core's CPU copy (`src/gl/blit.rs`): it
//!   reads the linear storage the shadow's planes are joined into when the
//!   kick retires, and a draw after a blit into an RGBA32 target loads the
//!   blitted words into its planes before it stores (checked with a colour
//!   mask).
//! - **Completeness and the errors**: RGBA32I/UI renderbuffers and textures
//!   are complete alone, beside other integer targets and with a
//!   DEPTH24_STENCIL8 renderbuffer (fbo.render.recreate_color); attachment
//!   queries name 32-bit integer channels; a blit between RGBA32I and
//!   RGBA32UI, to a normalized target or with GL_LINEAR is
//!   GL_INVALID_OPERATION.
//!
//! The stand-in GPU is the one of `tests/es3_rgba32_int_rt_gc.rs` (its
//! module doc): it executes each draw's fragment program in the
//! interpreter of `tests/common` and stores the PE's targets as the state
//! names them. Sources of the narrower formats are uploaded with
//! glTexImage2D, so nothing here depends on the model of a PE format other
//! than `G32R32F` and `R32F`. What the board's PE stores is the X2 rerun's
//! to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_rgba32_int_draw_blit_gc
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

/// A 2D texture of `w` x `h`, level 0 from `data` (tightly packed rows) or
/// without pixels.
fn texture(internal: GLenum, format: GLenum, ty: GLenum, w: u32, h: u32, data: Option<&[u8]>) -> GLuint {
    let mut t = 0;
    let px = data.map_or(core::ptr::null(), |d| d.as_ptr() as *const c_void);
    // SAFETY: plain GL calls; `data` holds the image's rows.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w as GLsizei, h as GLsizei, 0, format, ty, px);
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

/// Framebuffer `fb` bound to both targets, its status.
fn status(fb: GLuint) -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    }
}

/// glBlitFramebuffer of the whole `w` x `h` from `src`'s colour attachment
/// 0 into `dst`'s, NEAREST unless `filter` says otherwise; its GL error.
/// `flip` mirrors the destination rectangle on both axes.
fn blit(src: GLuint, dst: GLuint, w: u32, h: u32, flip: bool, filter: GLenum) -> GLenum {
    let (w, h) = (w as GLint, h as GLint);
    let d = if flip { [w, h, 0, 0] } else { [0, 0, w, h] };
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
        glBlitFramebuffer(0, 0, w, h, d[0], d[1], d[2], d[3], GL_COLOR_BUFFER_BIT, filter);
        let e = glGetError();
        glBindFramebuffer(GL_FRAMEBUFFER, dst);
        e
    }
}

/* ---- the cases ------------------------------------------------------------- */

/// Not tile-aligned on either axis: the shadow pads to 16 x 8.
const W: u32 = 13;
const H: u32 = 7;

/// An unsigned colour whose every bit matters (as the sibling test's).
const U: [u32; 4] = [0x8000_0001, 0xffff_ffff, 0xdead_beef, 0x0100_0001];

/// One colour from a uniform, unsigned and signed.
const FS_U: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp uvec4 u_c;\nlayout(location = 0) out highp uvec4 o;\nvoid main() { o = u_c; }\n";

const FS_I: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    uniform highp ivec4 u_c;\nlayout(location = 0) out highp ivec4 o;\nvoid main() { o = u_c; }\n";

/// The pixel's index, as the shaders below compute it.
fn idx(x: u32, y: u32) -> u32 {
    x + W * y
}

/* The shader executor's draw: each output's words a function of the pixel,
 * a float as its bits (useIntOutputs). */

const FS_EXEC_U: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    layout(location = 0) out highp uvec4 o;\n\
    void main() {\n\
      uint c = uint(gl_FragCoord.x) + 13u * uint(gl_FragCoord.y);\n\
      o = uvec4(floatBitsToUint(gl_FragCoord.x), floatBitsToUint(-gl_FragCoord.y),\n\
                ~(c * 0x9e3779b1u), (c << 24) | 0x00ffff00u | c);\n\
    }\n";

fn exec_u(x: u32, y: u32) -> [u32; 4] {
    let c = idx(x, y);
    [
        (x as f32 + 0.5).to_bits(),
        (-(y as f32 + 0.5)).to_bits(),
        !c.wrapping_mul(0x9e37_79b1),
        (c << 24) | 0x00ff_ff00 | c,
    ]
}

const FS_EXEC_I: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    layout(location = 0) out highp ivec4 o;\n\
    void main() {\n\
      int c = int(gl_FragCoord.x) + 13 * int(gl_FragCoord.y);\n\
      o = ivec4(floatBitsToInt(gl_FragCoord.y * -2.0), -c * 0x01000193,\n\
                c - 0x7fffffff, c ^ -0x5a5a5a5b);\n\
    }\n";

fn exec_i(x: u32, y: u32) -> [u32; 4] {
    let c = idx(x, y) as i32;
    [
        ((y as f32 + 0.5) * -2.0).to_bits(),
        (-c).wrapping_mul(0x0100_0193) as u32,
        (c - 0x7fff_ffff) as u32,
        (c ^ -0x5a5a_5a5b) as u32,
    ]
}

/// FragmentOutExecutor with one four-component output: an RGBA32UI and an
/// RGBA32I renderbuffer, each the only draw buffer, read back word for word.
#[test]
fn executor_output_into_rgba32_reads_back_exact() {
    for (internal, fs, signed, want) in
        [(GL_RGBA32UI, FS_EXEC_U, false, exec_u as fn(u32, u32) -> [u32; 4]), (GL_RGBA32I, FS_EXEC_I, true, exec_i)]
    {
        on_gc7000(W, H, || {
            let _fb = framebuffer(&[Att::Rb(renderbuffer(internal, W, H))]);
            let prog = program(fs);
            assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw into 0x{internal:x} is taken");
            let r = runs();
            let last = r.last().expect("the draw reached the GPU");
            assert_eq!(last.len(), 2, "two hardware targets: {last:?}");
            check(&format!("0x{internal:x}"), &read(0, W, H, signed), W, want);
        });
    }
}

/// FragmentOutExecutor with two outputs (a mat2x3 result: a column a
/// renderbuffer) and an integer one: RGBA32UI at 0 and 1, RGBA32I at 2;
/// six hardware targets, each attachment read back on its own.
#[test]
fn executor_three_outputs_into_rgba32_read_back_exact() {
    let fs = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
        layout(location = 0) out highp uvec4 o0;\nlayout(location = 1) out highp uvec4 o1;\n\
        layout(location = 2) out highp ivec4 o2;\n\
        void main() {\n\
          uint c = uint(gl_FragCoord.x) + 13u * uint(gl_FragCoord.y);\n\
          o0 = uvec4(floatBitsToUint(gl_FragCoord.x), floatBitsToUint(-gl_FragCoord.y),\n\
                     ~(c * 0x9e3779b1u), (c << 24) | 0x00ffff00u | c);\n\
          o1 = uvec4(c, c + 0x80000000u, 0xffffffffu - c, c * 0x00010001u);\n\
          int s = int(c);\n\
          o2 = ivec4(floatBitsToInt(gl_FragCoord.y * -2.0), -s * 0x01000193, s - 0x7fffffff, s ^ -0x5a5a5a5b);\n\
        }\n";
    on_gc7000(W, H, || {
        let _fb = framebuffer(&[
            Att::Rb(renderbuffer(GL_RGBA32UI, W, H)),
            Att::Rb(renderbuffer(GL_RGBA32UI, W, H)),
            Att::Rb(renderbuffer(GL_RGBA32I, W, H)),
        ]);
        let prog = program(fs);
        assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw is taken");
        let r = runs();
        let last = r.last().unwrap();
        assert_eq!(last.len(), 6, "three R,G planes and three B,A planes: {last:?}");
        assert!(last.iter().all(|t| t.1 == GC_PE_FORMAT_G32R32F), "{last:?}");
        check("o0", &read(0, W, H, false), W, exec_u);
        check("o1", &read(1, W, H, false), W, |x, y| {
            let c = idx(x, y);
            [c, c + 0x8000_0000, 0xffff_ffff - c, c.wrapping_mul(0x0001_0001)]
        });
        check("o2", &read(2, W, H, true), W, exec_i);
    });
}

/* glBlitFramebuffer to and from RGBA32I/UI: rc1-int-color-rt's formats. */

/// An integer colour format of fbo.blit.conversion.
#[derive(Clone, Copy, Debug)]
struct Fmt {
    internal: GLenum,
    format: GLenum,
    ty: GLenum,
    /// Bits of each channel; 0 where the format has none.
    bits: [u32; 4],
    signed: bool,
}

const fn f(internal: GLenum, format: GLenum, ty: GLenum, n: usize, b: u32, signed: bool) -> Fmt {
    let mut bits = [0; 4];
    let mut i = 0;
    while i < n {
        bits[i] = b;
        i += 1;
    }
    Fmt { internal, format, ty, bits, signed }
}

/// Every integer format the conversion cases pair with RGBA32I/UI.
const FORMATS: [Fmt; 17] = [
    f(GL_R8I, GL_RED_INTEGER, GL_BYTE, 1, 8, true),
    f(GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, 1, 8, false),
    f(GL_RG8I, GL_RG_INTEGER, GL_BYTE, 2, 8, true),
    f(GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, 2, 8, false),
    f(GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4, 8, true),
    f(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4, 8, false),
    f(GL_R16I, GL_RED_INTEGER, GL_SHORT, 1, 16, true),
    f(GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, 1, 16, false),
    f(GL_RG16I, GL_RG_INTEGER, GL_SHORT, 2, 16, true),
    f(GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, 2, 16, false),
    f(GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, 4, 16, true),
    f(GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, 4, 16, false),
    f(GL_R32I, GL_RED_INTEGER, GL_INT, 1, 32, true),
    f(GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, 1, 32, false),
    f(GL_RG32I, GL_RG_INTEGER, GL_INT, 2, 32, true),
    f(GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, 2, 32, false),
    Fmt {
        internal: GL_RGB10_A2UI,
        format: GL_RGBA_INTEGER,
        ty: GL_UNSIGNED_INT_2_10_10_10_REV,
        bits: [10, 10, 10, 2],
        signed: false,
    },
];

impl Fmt {
    /// The RGBA32 format of the same signedness.
    fn wide(&self) -> GLenum {
        if self.signed {
            GL_RGBA32I
        } else {
            GL_RGBA32UI
        }
    }

    /// A value of channel `ch` at pixel `c` inside the format's range,
    /// spread over all of it (a word's low `bits` bits, sign-extended); a
    /// channel the format lacks, 0 (alpha 1).
    fn value(&self, c: u32, ch: usize) -> u32 {
        let raw = c.wrapping_mul(0x9e37_79b1).wrapping_add((ch as u32 + 1).wrapping_mul(0x7f4a_7c15)).rotate_left(7);
        let b = self.bits[ch];
        match (b, self.signed) {
            (0, _) => u32::from(ch == 3),
            (32, _) => raw,
            (_, true) => (((raw << (32 - b)) as i32) >> (32 - b)) as u32,
            (_, false) => raw & ((1 << b) - 1),
        }
    }

    /// The pixels of [`Self::value`] as glTexImage2D takes them.
    fn upload(&self, w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for c in 0..w * h {
            if self.ty == GL_UNSIGNED_INT_2_10_10_10_REV {
                let v = (0..4).fold(0u32, |a, ch| a | self.value(c, ch) << (10 * ch as u32));
                out.extend_from_slice(&v.to_le_bytes());
                continue;
            }
            for ch in (0..4).filter(|&ch| self.bits[ch] != 0) {
                let v = self.value(c, ch).to_le_bytes();
                out.extend_from_slice(&v[..self.bits[ch] as usize / 8]);
            }
        }
        out
    }

    /// What reads back of a 32-bit value `v` stored into channel `ch`:
    /// saturated to the channel's width (tcu setPixel(IVec4)); a channel
    /// the format lacks reads 0, alpha 1.
    fn stored(&self, ch: usize, v: u32) -> u32 {
        let b = self.bits[ch];
        match (b, self.signed) {
            (0, _) => u32::from(ch == 3),
            (32, _) => v,
            (_, true) => (v as i32).clamp(-(1 << (b - 1)), (1 << (b - 1)) - 1) as u32,
            (_, false) => v.min((1 << b) - 1),
        }
    }
}

/// The pattern drawn into an RGBA32 source: every value range of the
/// conversion's saturation reached (both ends of 8, 10, 16 bits and the 2
/// bits of RGB10_A2UI's alpha, and inside them).
const FS_PATTERN_U: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    layout(location = 0) out highp uvec4 o;\n\
    void main() {\n\
      uint c = uint(gl_FragCoord.x) + 13u * uint(gl_FragCoord.y);\n\
      o = uvec4(c * 0x0fedcba9u, c * 3u, c * 800u, c % 5u);\n\
    }\n";

fn pattern_u(x: u32, y: u32) -> [u32; 4] {
    let c = idx(x, y);
    [c.wrapping_mul(0x0fed_cba9), c * 3, c * 800, c % 5]
}

const FS_PATTERN_I: &str = "#version 300 es\nprecision highp float;\nprecision highp int;\n\
    layout(location = 0) out highp ivec4 o;\n\
    void main() {\n\
      int c = int(gl_FragCoord.x) + 13 * int(gl_FragCoord.y);\n\
      o = ivec4(c * 0x0fedcba9, (c - 45) * 3, (c - 45) * 800, c - 0x7fffffc0);\n\
    }\n";

fn pattern_i(x: u32, y: u32) -> [u32; 4] {
    let c = idx(x, y) as i32;
    [c.wrapping_mul(0x0fed_cba9) as u32, ((c - 45) * 3) as u32, ((c - 45) * 800) as u32, (c - 0x7fff_ffc0) as u32]
}

/// fbo.blit.conversion.<fmt>_to_rgba32{i,ui}: the destination drawn first
/// (its planes live in the shadow), the source uploaded; after the blit
/// the RGBA32 target reads the source's values, the channels it lacks 0
/// and alpha 1. A draw after it with glColorMask(R, B) keeps the blitted
/// G and A: the blitted words are loaded into the planes.
#[test]
fn blit_each_integer_format_into_rgba32() {
    const K: [u32; 4] = [0xa5a5_5a5a, 0x0bad_f00d, 0x8765_4321, 0xfeed_face];
    for fm in FORMATS {
        on_gc7000(W, H, || {
            let wide = fm.wide();
            let dst = framebuffer(&[Att::Rb(renderbuffer(wide, W, H))]);
            let fs = if fm.signed { FS_EXEC_I } else { FS_EXEC_U };
            let prog = program(fs);
            assert_eq!(draw(prog, W, H), GL_NO_ERROR, "the draw into the RGBA32 destination");
            let data = fm.upload(W, H);
            let src = framebuffer(&[Att::Tex(texture(fm.internal, fm.format, fm.ty, W, H, Some(&data)))]);
            assert_eq!(blit(src, dst, W, H, false, GL_NEAREST), GL_NO_ERROR, "{fm:?} to 0x{wide:x}");
            let want = |x, y| core::array::from_fn(|ch| fm.stored(ch, fm.value(idx(x, y), ch)));
            check(&format!("0x{:x} to 0x{wide:x}", fm.internal), &read(0, W, H, fm.signed), W, want);

            /* a masked draw over the blitted target */
            let k = program(if fm.signed { FS_I } else { FS_U });
            if fm.signed {
                uniform4i(k, "u_c", K.map(|v| v as i32));
            } else {
                uniform4ui(k, "u_c", K);
            }
            // SAFETY: plain GL calls.
            unsafe { glColorMask(1, 0, 1, 0) };
            assert_eq!(draw(k, W, H), GL_NO_ERROR);
            // SAFETY: plain GL calls.
            unsafe { glColorMask(1, 1, 1, 1) };
            let _ = runs();
            check(
                &format!("0x{:x} to 0x{wide:x}, masked draw after", fm.internal),
                &read(0, W, H, fm.signed),
                W,
                |x, y| {
                    let b: [u32; 4] = want(x, y);
                    [K[0], b[1], K[2], b[3]]
                },
            );
        });
    }
}

/// fbo.blit.conversion.rgba32{i,ui}_to_<fmt>: the RGBA32 source drawn (its
/// words joined back from the planes), blitted into each format: every
/// channel saturated to the destination's width.
#[test]
fn blit_rgba32_into_each_integer_format() {
    for fm in FORMATS {
        on_gc7000(W, H, || {
            let wide = fm.wide();
            let src = framebuffer(&[Att::Rb(renderbuffer(wide, W, H))]);
            let (fs, pat): (_, fn(u32, u32) -> [u32; 4]) =
                if fm.signed { (FS_PATTERN_I, pattern_i) } else { (FS_PATTERN_U, pattern_u) };
            assert_eq!(draw(program(fs), W, H), GL_NO_ERROR, "the draw into the RGBA32 source");
            let _ = runs();
            check(&format!("0x{wide:x} source"), &read(0, W, H, fm.signed), W, pat);
            let dst = framebuffer(&[Att::Rb(renderbuffer(fm.internal, W, H))]);
            assert_eq!(blit(src, dst, W, H, false, GL_NEAREST), GL_NO_ERROR, "0x{wide:x} to {fm:?}");
            check(&format!("0x{wide:x} to 0x{:x}", fm.internal), &read(0, W, H, fm.signed), W, |x, y| {
                let p = pat(x, y);
                core::array::from_fn(|ch| fm.stored(ch, p[ch]))
            });
        });
    }
}

/// fbo.blit.conversion.rgba32{i,ui}_to_rgba32{i,ui}, flipped on both axes:
/// drawn target to drawn target, every word where the flip puts it.
#[test]
fn blit_rgba32_to_rgba32_flipped() {
    for (internal, fs, signed, pat) in
        [(GL_RGBA32UI, FS_EXEC_U, false, exec_u as fn(u32, u32) -> [u32; 4]), (GL_RGBA32I, FS_EXEC_I, true, exec_i)]
    {
        on_gc7000(W, H, || {
            let dst = framebuffer(&[Att::Rb(renderbuffer(internal, W, H))]);
            let prog = program(if signed { FS_PATTERN_I } else { FS_PATTERN_U });
            assert_eq!(draw(prog, W, H), GL_NO_ERROR);
            let src = framebuffer(&[Att::Tex(texture(
                internal,
                GL_RGBA_INTEGER,
                if signed { GL_INT } else { GL_UNSIGNED_INT },
                W,
                H,
                None,
            ))]);
            assert_eq!(draw(program(fs), W, H), GL_NO_ERROR);
            assert_eq!(blit(src, dst, W, H, true, GL_NEAREST), GL_NO_ERROR);
            let _ = runs();
            check(&format!("0x{internal:x} flipped"), &read(0, W, H, signed), W, |x, y| pat(W - 1 - x, H - 1 - y));
        });
    }
}

/* Completeness and the errors. */

/// RGBA32I/UI renderbuffers and textures are complete alone, beside the
/// other integer formats, and with a DEPTH24_STENCIL8 renderbuffer; the
/// attachment queries name 32-bit channels of the right type.
#[test]
fn rgba32_framebuffers_are_complete() {
    on_gc7000(W, H, || {
        for (internal, ty, comp) in [(GL_RGBA32I, GL_INT, GL_INT), (GL_RGBA32UI, GL_UNSIGNED_INT, GL_UNSIGNED_INT)] {
            let rb = renderbuffer(internal, W, H);
            let tex = texture(internal, GL_RGBA_INTEGER, ty, W, H, None);
            for att in [Att::Rb(rb), Att::Tex(tex)] {
                let fb = framebuffer(&[att]);
                let mut v: GLint = 0;
                // SAFETY: plain GL calls; one word out.
                unsafe {
                    for pname in [
                        GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
                        GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
                        GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
                        GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
                    ] {
                        glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v);
                        assert_eq!(v, 32, "0x{internal:x}: 0x{pname:x}");
                    }
                    glGetFramebufferAttachmentParameteriv(
                        GL_FRAMEBUFFER,
                        GL_COLOR_ATTACHMENT0,
                        GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE,
                        &mut v,
                    );
                    assert_eq!(v as GLenum, comp, "0x{internal:x}: component type");
                    /* fbo.render.recreate_color: with a depth-stencil renderbuffer */
                    let ds = renderbuffer(GL_DEPTH24_STENCIL8, W, H);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
                    assert_eq!(status(fb), GL_FRAMEBUFFER_COMPLETE, "0x{internal:x} with DEPTH24_STENCIL8");
                }
                assert_eq!(err(), GL_NO_ERROR);
            }
        }
        /* beside each other integer format, in draw buffers 0 and 1 */
        for fm in FORMATS {
            let _ = framebuffer(&[Att::Rb(renderbuffer(fm.wide(), W, H)), Att::Rb(renderbuffer(fm.internal, W, H))]);
        }
    });
}

/// A blit between RGBA32I and RGBA32UI, from RGBA32 to a normalized target,
/// or with GL_LINEAR is GL_INVALID_OPERATION and leaves the destination.
#[test]
fn rgba32_blit_errors() {
    on_gc7000(W, H, || {
        let i = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32I, W, H))]);
        // SAFETY: plain GL calls.
        unsafe { glClearBufferiv(GL_COLOR, 0, [-1, -2, -3, -4].as_ptr()) };
        let u = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H))]);
        // SAFETY: plain GL calls.
        unsafe { glClearBufferuiv(GL_COLOR, 0, U.as_ptr()) };
        let n = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA8, W, H))]);
        assert_eq!(blit(i, u, W, H, false, GL_NEAREST), GL_INVALID_OPERATION, "RGBA32I to RGBA32UI");
        assert_eq!(blit(u, i, W, H, false, GL_NEAREST), GL_INVALID_OPERATION, "RGBA32UI to RGBA32I");
        assert_eq!(blit(u, n, W, H, false, GL_NEAREST), GL_INVALID_OPERATION, "RGBA32UI to RGBA8");
        assert_eq!(blit(n, u, W, H, false, GL_NEAREST), GL_INVALID_OPERATION, "RGBA8 to RGBA32UI");
        let u2 = framebuffer(&[Att::Rb(renderbuffer(GL_RGBA32UI, W, H))]);
        assert_eq!(blit(u, u2, W, H, true, GL_LINEAR), GL_INVALID_OPERATION, "RGBA32UI with LINEAR");
        let _ = status(u);
        // SAFETY: plain GL calls.
        unsafe { glFinish() };
        let _ = runs();
        check("RGBA32UI left", &read(0, W, H, false), W, |_, _| U);
        let _ = status(i);
        check("RGBA32I left", &read(0, W, H, true), W, |_, _| [-1i32, -2, -3, -4].map(|v| v as u32));
    });
}
