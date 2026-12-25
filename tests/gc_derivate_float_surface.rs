// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the dEQP-GLES3
//! `shaders.derivate.*.fbo_float.*` and `texture.float_*` cases
//! (tools/cts/x2-gles3-families/gc-derivate-float-surface.txt). dEQP's
//! "float" surface is an RGBA32UI renderbuffer (es3fShaderDerivateTests.cpp:92,
//! :732) that the fragment shader writes with `floatBitsToUint`; the GL core
//! refused every draw into it with GL_INVALID_OPERATION, because the back end
//! did not render RGBA32I/UI (`GC_INTEGER_RT_FORMATS`).
//!
//! The back end now draws a 128-bit attachment as Mesa's etnaviv does: two
//! 64-bit `G32R32F` planes, two hardware targets, in the two-plane tiled
//! shadow of `src/vivante/wide_target.rs`, and clears it in two passes, one a
//! plane (docs/notes/gc-derivate-float-surface.md). This file drives the
//! case's GL calls through the GL core and the Vivante back end on a stand-in
//! OSAL that keeps every submitted stream (as tests/es3_int_rt_gc.rs) and
//! checks:
//!
//! - the case's clear, derivative draw and integer read-back raise no GL
//!   error, and neither the GL core (the fragment shader's plane variant,
//!   whose B,A store is colour output 4) nor the back end refuses the draw;
//! - the draw's words: PE_COLOR_FORMAT and the second bank target G32R32F,
//!   both UIF32, RT_COUNT two targets, the B,A plane at the plane offset of
//!   the R,G plane's shadow, the 8-byte plane stride, SINGLE_BUFFER(2), and
//!   a register of its own feeding the B,A plane;
//! - glClearBufferuiv: the R,G pass with (R,G,B,A) into the R,G plane only,
//!   the B,A pass with (B,A,B,A) into the B,A plane only;
//! - the planes round-trip bit for bit (words with the sign bit, above 2^24):
//!   an RGBA32UI texture drawn into is read back as it was (the stand-in GPU
//!   writes nothing). The rig turns owned storage on
//!   (`vivante::owned::set_enabled`), so the texture is the back end's
//!   two-plane tiled layout, rendered in place with no shadow; the
//!   renderbuffer still renders through the shadow's split and join.
//!
//! What it cannot see: the GPU. Whether the GC7000UL's PE keeps all 32 bits
//! of each word on a G32R32F plane of an MRT is the board's (the probe of
//! docs/notes/gc-128bit-render-targets.md, and the X2 rerun of the cases).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_derivate_float_surface
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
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
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;
use yakogl::vivante::wide_target::{plane_offset, stride};

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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

/// The writes of the streams submitted since `kicks0`.
fn writes_since(kicks0: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage */
        yakogl::vivante::owned::set_enabled(true);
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
        /* leaked, not freed, as tests/es3_int_rt_gc.rs: an address a static
         * still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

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

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_coord".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/* ---- the dEQP case ------------------------------------------------------- */

const W: u32 = 16;
const H: u32 = 16;

/// The case's vertex shader (es3fShaderDerivateTests.cpp genVertexSource).
const VS: &str = "#version 300 es\n\
in highp vec4 a_position;\n\
in highp vec4 a_coord;\n\
out highp vec4 v_coord;\n\
void main (void)\n\
{\n\
\tgl_Position = a_position;\n\
\tv_coord = a_coord;\n\
}\n";

/// The fbo_float case's fragment shader for `dfdx` of a highp vec4: the
/// derivative packed into the RGBA32UI target with `floatBitsToUint`
/// (es3fShaderDerivateTests.cpp:1084-1099).
const FS: &str = "#version 300 es\n\
layout(location = 0) out mediump uvec4 o_color;\n\
in highp vec4 v_coord;\n\
uniform highp vec4 u_scale;\n\
uniform highp vec4 u_bias;\n\
void main (void)\n\
{\n\
\thighp vec4 res = dFdx(v_coord) * u_scale + u_bias;\n\
\to_color = floatBitsToUint(res);\n\
}\n";

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
static COORD: [f32; 16] = [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.5, 1.0, 1.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0];
static INDICES: [u16; 6] = [0, 2, 1, 2, 3, 1];

/// The case's FBO: one RGBA32UI renderbuffer at colour attachment 0.
fn float_fbo() -> GLuint {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA32UI, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "the RGBA32UI framebuffer");
    fb
}

/// The case's draw: the clear, the derivative quad, the integer read-back.
/// Returns the words of the draw's streams (the clear's left out).
fn derivate_draw() -> (Vec<(u32, u32)>, Vec<u32>) {
    let prog = program(VS, FS);
    // SAFETY: plain GL calls; the arrays are statics.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glClearColor(0.125, 0.25, 0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glDisable(GL_DITHER);
        assert_eq!(glGetError(), GL_NO_ERROR, "glClear of the float surface");
        glFinish();
        let kicks0 = kicks();
        glUseProgram(prog);
        glUniform4f(glGetUniformLocation(prog, c"u_scale".as_ptr()), 1.0, 1.0, 1.0, 1.0);
        glUniform4f(glGetUniformLocation(prog, c"u_bias".as_ptr()), 0.0, 0.0, 0.0, 0.0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, COORD.as_ptr() as *const c_void);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "the derivative draw into the float surface");
        glFinish();
        let w = writes_since(kicks0);
        let mut px = vec![0u32; (W * H * 4) as usize];
        glReadPixels(
            0,
            0,
            W as GLsizei,
            H as GLsizei,
            GL_RGBA_INTEGER,
            GL_UNSIGNED_INT,
            px.as_mut_ptr() as *mut c_void,
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "the integer read-back");
        (w, px)
    }
}

/// The fbo_float case's GL calls raise no error and the back end draws
/// them: nothing refused.
#[test]
fn the_float_surface_case_draws_without_an_error() {
    on_gc7000(|| {
        float_fbo();
        let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
        let (w, _) = derivate_draw();
        assert!(w.iter().any(|&(r, _)| r == GC_PE_COLOR_FORMAT), "the draw reached the PE");
        /* the GL core drops a draw whose plane variant does not compile
         * without a GL error (`wide128_select`): counted, so asked here */
        assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "nothing refused");
    });
}

/// The draw's words: the RGBA32UI attachment is two G32R32F planes in one
/// tiled two-plane shadow, both in the UIF32 output mode, each fed by a
/// register of its own.
#[test]
fn the_float_surface_is_two_g32r32f_planes() {
    on_gc7000(|| {
        float_fbo();
        let (w, _) = derivate_draw();
        let color = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
        assert_eq!((color >> 24) & 0x7f, GC_PE_FORMAT_G32R32F, "the R,G plane: FORMAT_EXT G32R32F");
        let control = last(&w, GC_PS_CONTROL).expect("PS_CONTROL");
        assert_eq!((control >> 8) & 0x7, 1, "RT_COUNT: two hardware targets");
        let ext = last(&w, GC_PS_CONTROL_EXT).expect("PS_CONTROL_EXT");
        assert_eq!(ext & 0x7, GC_PS_OUTPUT_MODE_UIF32, "the R,G plane: UIF32");
        assert_eq!((ext >> 4) & 0x7, GC_PS_OUTPUT_MODE_UIF32, "the B,A plane: UIF32");
        let config = last(&w, pe_rt_config_8(1)).expect("PE_RT_CONFIG of the B,A plane");
        assert_eq!(config & rt_config_format(0x3f), rt_config_format(GC_PE_FORMAT_G32R32F), "the B,A plane: G32R32F");
        assert_eq!(config & 0xffff, stride(W), "the B,A plane: the 8-byte plane's tiled stride");
        assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(stride(W)), "the R,G plane: the same stride");
        assert_eq!(stride(W), W * 8);
        let rg = last(&w, pe_pipe_color_addr(0)).expect("PE_PIPE_COLOR_ADDR(0)");
        assert_eq!(rg & 0xfff, 0, "the shadow starts on a page");
        let ba = last(&w, pe_rt_addr_8_pipe(1, 0)).expect("PE_RT_ADDR of the B,A plane");
        assert_eq!(ba as usize, rg as usize + plane_offset(W, H), "the B,A plane half-way into the shadow");
        let logic = last(&w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
        assert_eq!(logic & pe_logic_op_single_buffer(3), pe_logic_op_single_buffer(2), "SINGLE_BUFFER(2), tiled");
        let out = last(&w, GC_PS_OUTPUT_REG).expect("PS_OUTPUT_REG");
        assert_ne!(out & 0xff, (out >> 8) & 0xff, "the B,A plane is fed by its own register: {out:#x}");
    });
}

/// glClearBufferuiv: two passes of the clear quad, the R,G plane with
/// (R,G,B,A), whose x,y it stores, then the B,A plane alone with
/// (B,A,B,A).
#[test]
fn a_clear_writes_each_plane_its_half() {
    on_gc7000(|| {
        float_fbo();
        let bits: [u32; 4] = [0x8000_0000, 0xffff_ffff, 0x0100_0001, 0xdead_beef];
        let kicks0 = kicks();
        // SAFETY: four values; plain GL calls.
        unsafe {
            glClearBufferuiv(GL_COLOR, 0, bits.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "glClearBufferuiv");
            glFinish();
        }
        let w = writes_since(kicks0);
        let rg_masks: Vec<u32> = all(&w, GC_PE_COLOR_FORMAT).iter().map(|v| (v >> 8) & 0xf).collect();
        let ba_masks: Vec<u32> = all(&w, pe_halti5_rt_colormask(1)).iter().map(|v| (v >> 4) & 0xf).collect();
        assert_eq!(rg_masks, [0x3, 0], "the R,G plane: written by the first pass alone");
        assert_eq!(ba_masks, [0, 0x3], "the B,A plane: written by the second pass alone");
        let ps: Vec<u32> = w
            .iter()
            .filter(|(r, _)| (GC_SH_HALTI5_UNIFORMS_PS..GC_SH_HALTI5_UNIFORMS_PS + 0x2000).contains(r))
            .map(|(_, v)| *v)
            .collect();
        let first = ps.windows(4).position(|q| q == bits).expect("the first pass's constant is (R,G,B,A)");
        let second = [bits[2], bits[3], bits[2], bits[3]];
        assert!(ps[first + 4..].windows(4).any(|q| q == second), "the second pass's constant is (B,A,B,A): {ps:x?}");
    });
}

/// The planes hold every bit of every word: an RGBA32UI texture drawn into
/// (the stand-in GPU writes nothing) reads back as it was uploaded: the
/// texture is owned storage, its two planes rendered in place and read back
/// through the owned layout (no shadow).
#[test]
fn the_planes_round_trip_bit_exact() {
    on_gc7000(|| {
        let words = [0x8000_0000u32, 0xffff_ffff, 0x0100_0001, 0xdead_beef, 0x7fff_ffff, 0, 0xffff_ff01, 0x1234_5678];
        let texels: Vec<u32> = (0..W * H * 4).map(|i| words[(i % 8) as usize] ^ (i / 4)).collect();
        let (mut tex, mut fb) = (0, 0);
        // SAFETY: plain GL calls; `texels` holds W * H RGBA32UI texels.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA32UI as GLint,
                W as GLsizei,
                H as GLsizei,
                0,
                GL_RGBA_INTEGER,
                GL_UNSIGNED_INT,
                texels.as_ptr() as *const c_void,
            );
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            assert_eq!(glGetError(), GL_NO_ERROR, "the RGBA32UI texture framebuffer");
            let prog = program(VS, FS);
            glViewport(0, 0, W as GLsizei, H as GLsizei);
            glUseProgram(prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            glEnableVertexAttribArray(1);
            glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, COORD.as_ptr() as *const c_void);
            let untiled0 = yakogl::vivante::wide_target::counts().1;
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
            assert_eq!(glGetError(), GL_NO_ERROR, "the draw into the RGBA32UI texture");
            glFinish();
            let mut px = vec![0u32; (W * H * 4) as usize];
            glReadPixels(
                0,
                0,
                W as GLsizei,
                H as GLsizei,
                GL_RGBA_INTEGER,
                GL_UNSIGNED_INT,
                px.as_mut_ptr() as *mut c_void,
            );
            assert_eq!(glGetError(), GL_NO_ERROR, "the integer read-back");
            /* the texture's storage is the back end's own two-plane layout
             * (owned storage): the draw renders both planes in place, and
             * no shadow is untiled into it */
            assert_eq!(
                yakogl::vivante::wide_target::counts().1 - untiled0,
                0,
                "an owned RGBA32UI level is rendered in place, not through a shadow"
            );
            let first_bad = px.iter().zip(&texels).position(|(a, b)| a != b);
            assert_eq!(first_bad, None, "word {first_bad:?} changed on the way through the planes");
        }
    });
}
