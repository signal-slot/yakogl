// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): the highp dEQP-GLES3
//! `shaders.derivate.*.texture.float_{fastest,nicest}.*_highp` cases
//! (they read back the clear colour until 510e973de). A highp case
//! samples an RGBA32F texture and writes the derivative with
//! `floatBitsToUint` into dEQP's "float" surface, an RGBA32UI renderbuffer;
//! the mediump cases write an RGBA8 surface and passed.
//!
//! Such a fragment shader needs two keys at once: its look-up of the 128-bit
//! texture split into two G32R32F plane look-ups (`wide128::set_compile_planes`)
//! and its colour output on the 128-bit target split into two plane stores
//! (`wide128_rt::set_compile_rt_planes`). The compiler had one entry for each
//! key and none for both, so the GL core dropped every such draw, with no GL
//! error (`w128_variant_for`, "no compiler entry joins ..."): the case read
//! back the clear colour and failed with no message. The entry of both keys
//! is `shaderc::wide128_rt_variant` (docs/notes/gc-128bit-render-targets.md,
//! "One variant for both keys").
//!
//! This file drives the case's GL calls through the GL core and the Vivante
//! back end on a stand-in OSAL that keeps every submitted stream and checks:
//!
//! - the draw raises no GL error and is not refused, by the GL core or the
//!   back end;
//! - the program's plane variant slot holds both keys (the fragment sampler
//!   plane key with unit 0's companion, the render-target key of output 0),
//!   compiled, and its USC is the one the draw states;
//! - the draw's words: two UIF32 G32R32F targets, the B,A plane fed by a
//!   register of its own.
//!
//! What it cannot see: the GPU (the stand-in writes no pixel). Whether the
//! derivatives come out right is the board's (the cases pass on the X2).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_derivate_float_highp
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
use yakogl::shaderc::online::vivante::wide128_rt::RtPlanes;
use yakogl::shaderc::Wide128Planes;
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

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
out highp vec2 v_texCoord;\n\
void main (void)\n\
{\n\
\tgl_Position = a_position;\n\
\tv_texCoord = a_coord.xy;\n\
}\n";

/// The texture case's fragment shader for `dfdx` of a highp vec4, on the
/// float surface: the derivative of the texel, packed with
/// `floatBitsToUint`.
const FS: &str = "#version 300 es\n\
layout(location = 0) out mediump uvec4 o_color;\n\
in highp vec2 v_texCoord;\n\
uniform highp sampler2D u_sampler;\n\
uniform highp vec4 u_scale;\n\
uniform highp vec4 u_bias;\n\
void main (void)\n\
{\n\
\thighp vec4 res = dFdx(texture(u_sampler, v_texCoord)) * u_scale + u_bias;\n\
\to_color = floatBitsToUint(res);\n\
}\n";

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
static COORD: [f32; 16] = [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.5, 1.0, 1.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0];
static INDICES: [u16; 6] = [0, 2, 1, 2, 3, 1];

/// The case's FBO: one RGBA32UI renderbuffer at colour attachment 0.
fn float_fbo() {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA32UI, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "the RGBA32UI framebuffer");
}

/// The case's texture: a 16x16 RGBA32F gradient on unit 0, nearest
/// filtered (RGBA32F is not filterable).
fn float_texture() {
    let texels: Vec<f32> = (0..W * H).flat_map(|i| [(i % W) as f32, (i / W) as f32, 0.5, 1.0]).collect();
    let mut tex = 0;
    // SAFETY: plain GL calls; `texels` holds W * H RGBA32F texels.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA32F as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_RGBA,
            GL_FLOAT,
            texels.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "the RGBA32F texture");
}

/// The case's draw into the float surface; the program and the words of the
/// draw's streams.
fn derivate_draw() -> (GLuint, Vec<(u32, u32)>) {
    let prog = program(VS, FS);
    // SAFETY: plain GL calls; the arrays are statics.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        let clear = [0u32; 4];
        glClearBufferuiv(GL_COLOR, 0, clear.as_ptr());
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the clear of the float surface");
        let kicks0 = kicks();
        glUseProgram(prog);
        glUniform1i(glGetUniformLocation(prog, c"u_sampler".as_ptr()), 0);
        glUniform4f(glGetUniformLocation(prog, c"u_scale".as_ptr()), 1.0, 1.0, 1.0, 1.0);
        glUniform4f(glGetUniformLocation(prog, c"u_bias".as_ptr()), 0.0, 0.0, 0.0, 0.0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, COORD.as_ptr() as *const c_void);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "the derivative draw into the float surface");
        glFinish();
        (prog, writes_since(kicks0))
    }
}

/// The highp texture case's draw is not refused: the GL core compiles its
/// fragment shader with both keys and the back end draws it.
#[test]
fn the_highp_float_texture_case_draws() {
    on_gc7000(|| {
        float_fbo();
        float_texture();
        let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
        let (_, w) = derivate_draw();
        assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "nothing refused");
        assert!(w.iter().any(|&(r, _)| r == GC_PE_COLOR_FORMAT), "the draw reached the PE");
    });
}

/// The program's plane variant slot holds both keys, compiled, and the draw
/// states its fragment shader.
#[test]
fn one_variant_holds_both_keys_and_is_drawn() {
    on_gc7000(|| {
        float_fbo();
        float_texture();
        let (prog, w) = derivate_draw();
        let s = rt_planes_draw_state(prog).expect("the draw asked for the render-target key");
        assert_eq!(s.last, [RtPlanes::NONE, RtPlanes { mask: 1 }], "output 0 on the 128-bit target");
        let (_, planes) = wide128_draw_state(prog).expect("the draw asked for the plane key");
        assert_eq!(planes[0], Wide128Planes::NONE, "the vertex stage samples nothing");
        assert_eq!(planes[1].mask, 1, "unit 0 is sampled as two planes");
        let slots: Vec<_> = s.slots.iter().flatten().collect();
        assert_eq!(slots.len(), 1, "one slot: {slots:?}");
        let v = slots[0];
        assert_eq!((v.planes, v.rt), (planes, RtPlanes { mask: 1 }), "both keys in one slot");
        assert!(!v.missing, "compiled, not refused");
        assert_ne!(v.fs_usc_gpu, s.own_fs_usc_gpu, "the variant, not the program's own shader");
        assert!(w.iter().any(|&(_, val)| val == v.fs_usc_gpu as u32), "the draw states the variant's USC");
    });
}

/// The draw's words: the two G32R32F planes in the UIF32 output mode, the
/// B,A plane fed by its own register.
#[test]
fn the_draw_writes_both_planes() {
    on_gc7000(|| {
        float_fbo();
        float_texture();
        let (_, w) = derivate_draw();
        let color = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
        assert_eq!((color >> 24) & 0x7f, GC_PE_FORMAT_G32R32F, "the R,G plane: G32R32F");
        let control = last(&w, GC_PS_CONTROL).expect("PS_CONTROL");
        assert_eq!((control >> 8) & 0x7, 1, "RT_COUNT: two hardware targets");
        let ext = last(&w, GC_PS_CONTROL_EXT).expect("PS_CONTROL_EXT");
        assert_eq!(ext & 0x7, GC_PS_OUTPUT_MODE_UIF32, "the R,G plane: UIF32");
        assert_eq!((ext >> 4) & 0x7, GC_PS_OUTPUT_MODE_UIF32, "the B,A plane: UIF32");
        let out = last(&w, GC_PS_OUTPUT_REG).expect("PS_OUTPUT_REG");
        assert_ne!(out & 0xff, (out >> 8) & 0xff, "the B,A plane is fed by its own register: {out:#x}");
    });
}
