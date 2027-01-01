// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): a draw writes a state group only when its words differ
//! from the ones the open stream holds last for it (src/vivante/dedup.rs,
//! fix F2 of docs/notes/gl-draw-fixed-cost.md).
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every allocation in host memory and every
//! submitted stream. Each stream is decoded: how often a group's registers
//! are written, and the register file as the stream has loaded it at each
//! DRAW_INSTANCED.
//!
//! * Two identical draws write the state once; the flushes, the stalls and
//!   the prefetches are written at both.
//! * A draw with one changed state writes that group again and no other.
//! * The texture group's key: each field of a binding that its words depend
//!   on, changed alone, gives new words; an equal binding writes nothing and
//!   builds no descriptor; a binding with a `depth_id` has no key.
//! * Every path that forgets the groups makes the next draw write all of
//!   them: a new stream, the mipmap chain's kicks, the depth resolve, the
//!   skip switched off and on.
//! * A mixed sequence (clears, three programs, uniforms, blending, viewport
//!   and scissor, client and buffer arrays, indexed draws, a texture with a
//!   GPU-made chain, depth test) leaves every draw with the register file it
//!   has with every group written at every draw: what the GPU renders is
//!   what it rendered before.
//! * Whether a shader reads a uniform buffer is searched once a stream: a
//!   program with a uniform block and one without, drawn in turn and relinked,
//!   each get the answer of their own link. Not in a report-es2 build:
//!   uniform buffers are ES 3.0.
//!
//! What it cannot see: the GPU. That a register written once keeps its value
//! across the draws of one stream is the hardware's (and etnaviv's) model.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_state_dedup
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesDraw, GlesTextureBind, TexelAspect, TexelRect, GLES_SWIZZLE_ONE, GLES_TEXBIND_OWNED_DEPTH,
    GLES_TEXFMT_D24S8, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_R32F, GLES_TEXFMT_RGB565, GLES_TEXFMT_RGBA32F,
    GLES_TEXFMT_RGBA8, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE, GLES_WRAP_CLAMP_TO_EDGE,
};
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawElements};
#[cfg(not(feature = "report-es2"))]
use yakogl::gl::es3::glBindBufferBase;
use yakogl::gl::framebuffer::{glBindFramebuffer, glCheckFramebufferStatus, glFramebufferTexture2D, glGenFramebuffers};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glGetUniformLocation, glLinkProgram,
    glUniform1i, glUniform4f, glUseProgram,
};
#[cfg(not(feature = "report-es2"))]
use yakogl::gl::program::{glDetachShader, glGetAttachedShaders};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{
    glBlendFunc, glClear, glClearColor, glDepthFunc, glDisable, glEnable, glFinish, glFlush, glGetError, glPixelStorei,
    glScissor, glViewport,
};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::{ShcShader, ShcUniform, SHC_UNIFORM_NO_BLOCK};
use yakogl::vivante::backend::{gc_init, gc_kick_id, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::dedup::{self, Group, GROUPS};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;
use yakogl::vivante::state::{GcDraw, GcFrame};
use yakogl::vivante::texture::emit_textures;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
}

/// One kick's texture descriptors: their words by address.
type Descriptors = BTreeMap<u32, Vec<u32>>;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// Of each kick, the words of every texture descriptor its stream points
    /// a slot at, by address, as they were at the submit.
    descs: Vec<Descriptors>,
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
        let mut descs = BTreeMap::new();
        walk(
            &words,
            |r, v| {
                if is_descriptor_addr(r) {
                    descs.entry(v).or_insert_with(|| read_words(&p.allocs, u64::from(v), GC_TEXDESC_BYTES / 4));
                }
            },
            || {},
        );
        p.kicks.push(words);
        p.descs.push(descs);
        p.fence += 1;
        p.fence
    })
}

/// Is `reg` one of the slots' NTE_DESCRIPTOR_ADDR?
fn is_descriptor_addr(reg: u32) -> bool {
    (0..32).any(|i| reg == nte_descriptor_addr(i))
}

/// `n` words of the stand-in's memory at `gpu` (empty if no allocation
/// holds them all).
fn read_words(allocs: &BTreeMap<u64, Alloc>, gpu: u64, n: usize) -> Vec<u32> {
    let Some((base, a)) = allocs.range(..=gpu).next_back() else { return Vec::new() };
    let off = (gpu - base) as usize;
    if off + 4 * n > a.mem.len() * 8 {
        return Vec::new();
    }
    // SAFETY: inside the allocation (checked just above).
    unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off) as *const u32, n) }.to_vec()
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

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context. The stand-in starts empty and hands out the same
/// addresses as at the last start (the memory of earlier cases is leaked,
/// not reused), so two runs of one GL sequence get the same streams.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

/// A linked program of `vs` and `fs`, attribute `p` at 0 and `q` at 1.
fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glBindAttribLocation(p, 1, c"q".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const FLAT_VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FLAT_FS: &str = "precision mediump float;\nuniform vec4 c;\nvoid main() { gl_FragColor = c; }\n";
const VARYING_VS: &str = "attribute vec4 p;\nattribute vec4 q;\nvarying vec4 v;\n\
                          void main() { v = q; gl_Position = p; }\n";
const VARYING_FS: &str = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";
const TEX_VS: &str = "attribute vec4 p;\nvarying vec2 t;\n\
                      void main() { t = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
const TEX_FS: &str = "precision mediump float;\nuniform sampler2D s;\nvarying vec2 t;\n\
                      void main() { gl_FragColor = texture2D(s, t); }\n";

/// A strip over the target, at z 0.5, then one colour a vertex.
static QUAD: [f32; 32] = [
    -1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0, //
    1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
];
static INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// A 64x64 RGBA8 texture, its name; `data` its texels or none.
fn texture(w: u32, h: u32, data: Option<&[u8]>) -> GLuint {
    let mut tex: GLuint = 0;
    // SAFETY: plain GL calls; `data` holds w x h texels when given.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            data.map_or(core::ptr::null(), |d| d.as_ptr() as *const c_void),
        );
    }
    no_error("glTexImage2D");
    tex
}

/// A framebuffer with a fresh 64x64 texture as its colour, bound.
fn render_target() -> GLuint {
    let tex = texture(64, 64, None);
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "the texture's framebuffer");
        glViewport(0, 0, 64, 64);
    }
    no_error("the render target");
    tex
}

/// A buffer holding [`QUAD`], bound to GL_ARRAY_BUFFER and fed to attribute
/// 0 (positions) and 1 (colours).
fn quad_buffer() -> GLuint {
    let mut vbo: GLuint = 0;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&QUAD) as GLsizeiptr,
            QUAD.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, (16 * 4) as *const c_void);
    }
    no_error("the quad buffer");
    vbo
}

fn draw() {
    // SAFETY: a plain GL call on the bound arrays.
    unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
    no_error("glDrawArrays");
}

fn set_colour(prog: GLuint, rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        let l = glGetUniformLocation(prog, c"c".as_ptr());
        assert!(l >= 0, "uniform c");
        glUniform4f(l, rgba[0], rgba[1], rgba[2], rgba[3]);
    }
}

/// The streams submitted since the last call.
fn take_kicks() -> Vec<Vec<u32>> {
    with_platform(|p| {
        p.descs.clear();
        core::mem::take(&mut p.kicks)
    })
}

/// [`take_kicks`], with each kick's descriptors.
fn take_kicks_and_descriptors() -> (Vec<Vec<u32>>, Vec<Descriptors>) {
    with_platform(|p| (core::mem::take(&mut p.kicks), core::mem::take(&mut p.descs)))
}

/// Walk a stream's commands: `f(reg, value)` for every register a
/// LOAD_STATE writes, `draw()` at every DRAW_INSTANCED.
fn walk(words: &[u32], mut f: impl FnMut(u32, u32), mut draw: impl FnMut()) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    f(base + 4 * k as u32, words[i + 1 + k]);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                draw();
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
}

/// How often `reg` is written in `words`.
fn writes(words: &[u32], reg: u32) -> usize {
    let mut n = 0;
    walk(words, |r, _| n += usize::from(r == reg), || {});
    n
}

fn draws(words: &[u32]) -> usize {
    let mut n = 0;
    walk(words, |_, _| {}, || n += 1);
    n
}

/// The register file as the stream has loaded it at each draw.
fn draw_regs(words: &[u32]) -> Vec<BTreeMap<u32, u32>> {
    let regs = core::cell::RefCell::new(BTreeMap::new());
    let mut out = Vec::new();
    walk(
        words,
        |r, v| {
            regs.borrow_mut().insert(r, v);
        },
        || out.push(regs.borrow().clone()),
    );
    out
}

/// One register of each group, and what is written at every draw whatever
/// the groups do.
const VERTEX: u32 = nfe_generic_attrib_config1(0);
const STREAMS: u32 = nfe_vertex_streams_base_addr(0);
const GROUP_REGS: [(Group, u32); 9] = [
    (Group::Vertex, VERTEX),
    (Group::Streams, STREAMS),
    (Group::Raster, GC_PA_CONFIG),
    (Group::Ra, GC_RA_CONTROL),
    (Group::Msaa, GC_GL_MULTI_SAMPLE_CONFIG),
    (Group::Pe, GC_PE_DEPTH_CONFIG),
    (Group::Shader, GC_VS_OUTPUT_COUNT),
    (Group::Program, GC_VS_INST_ADDR),
    (Group::Textures, GC_VS_SAMPLER_BASE),
];
const EVERY_DRAW: [u32; 2] = [GC_TS_FLUSH_CACHE, GC_VS_ICACHE_PREFETCH];

/// How often each group's register is written in `words`.
fn group_writes(words: &[u32]) -> Vec<(Group, usize)> {
    GROUP_REGS.iter().map(|&(g, r)| (g, writes(words, r))).collect()
}

/// What [`group_writes`] reads for every group written `n` times.
fn every_group(n: usize) -> Vec<(Group, usize)> {
    GROUP_REGS.iter().map(|&(g, _)| (g, n)).collect()
}

/// The GPU mipmap chains made since the back end started.
fn mip_chains() -> u32 {
    extern "C" {
        fn gc_backend_mip_chains(made: *mut u32, refused: *mut u32);
    }
    let mut made = 0u32;
    // SAFETY: one valid u32 out-pointer, the other null.
    unsafe { gc_backend_mip_chains(&mut made, core::ptr::null_mut()) };
    made
}

/// A program drawing flat colour into a fresh target from the quad buffer,
/// in use: the setting of the first three tests. One draw is made and
/// finished first: the process's first draw writes
/// GL_VARYING_COMPONENT_USE (whatever an earlier client left there,
/// `shader.rs` `emit_shader_state`) and the next one does not, so their
/// shader groups differ.
fn flat_setup() -> GLuint {
    render_target();
    quad_buffer();
    let p = program(FLAT_VS, FLAT_FS);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    set_colour(p, [0.25, 0.5, 0.75, 1.0]);
    no_error("the flat setup");
    let _ = take_kicks();
    p
}

/* ---- the texture group's key --------------------------------------------------------- */

/// Host memory for one [`GcFrame`]: `texture::emit_textures` on its own, so
/// that a binding's fields can be changed one at a time, which GL calls
/// cannot do.
struct TexRig {
    f: GcFrame,
    stream: Vec<u32>,
    arena: Vec<u64>,
}

/// Where the arena of a [`TexRig`] is, for the GPU.
const ARENA_GPU: u64 = 0x1000_0000;

impl TexRig {
    fn new() -> TexRig {
        let (mut stream, mut arena) = (vec![0u32; 4096], vec![0u64; 32 * 1024]);
        let mut f = GcFrame::ZERO;
        f.w = GcCmd { words: stream.as_mut_ptr(), used: 0, cap: stream.len() as u32, overflow: false };
        let cpu = arena.as_mut_ptr() as *mut c_void;
        f.arena = OsalGpuMem { cpu, gpu: ARENA_GPU, phys: ARENA_GPU, size: arena.len() * 8, impl_: cpu };
        dedup::invalidate();
        TexRig { f, stream, arena }
    }

    /// The words one draw with these shaders and bindings adds.
    fn emit(&mut self, sh: [&ShcShader; 2], fs: &[GlesTextureBind], vs: &[GlesTextureBind]) -> Vec<u32> {
        let gl = GlesDraw::ZERO;
        let mut d = GcDraw::new(&gl, sh[0], sh[1]);
        (d.textures, d.vs_textures) = (fs, vs);
        let from = self.f.w.used as usize;
        assert_eq!(emit_textures(&mut self.f, &d), 0);
        assert!(!self.f.w.overflow, "the stream has room");
        self.stream[from..self.f.w.used as usize].to_vec()
    }

    /// What `words` say: each register's value, an NTE_DESCRIPTOR_ADDR's the
    /// words of the descriptor there.
    fn meaning(&self, words: &[u32]) -> Vec<(u32, Vec<u32>)> {
        let mut out = Vec::new();
        walk(
            words,
            |r, v| {
                let v = if is_descriptor_addr(r) {
                    let at = (u64::from(v) - ARENA_GPU) as usize / 8;
                    self.arena[at..at + GC_TEXDESC_BYTES / 8]
                        .iter()
                        .flat_map(|w| [*w as u32, (*w >> 32) as u32])
                        .collect()
                } else {
                    vec![v]
                };
                out.push((r, v));
            },
            || {},
        );
        out
    }
}

/// An RGBA8 2D texture of three levels, no compare.
fn rgba8_bind() -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        layers: 1,
        base_gpu: 0x2000_0000,
        width: 32,
        height: 16,
        stride_texels: 32,
        bytes: 32 * 16 * 4,
        mip_filter: 1,
        mip_levels: 3,
        compare_op: 16,
        ..GlesTextureBind::ZERO
    }
}

/// Each field of a binding that a texture word depends on, changed alone
/// between two draws: the second writes the group, and its words (the
/// descriptors by what they hold) are not the first's. Then the same binding
/// again writes nothing. Every key hit is checked (`dedup::set_verify`, on in
/// this build).
#[test]
fn each_bind_field_the_texture_words_depend_on_writes_them_again() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    type Bind = GlesTextureBind;
    let rgba8 = rgba8_bind();
    let volume = Bind { type_: GLES_TEXTYPE_3D, layers: 4, ..rgba8 };
    let depth = Bind { format: GLES_TEXFMT_R32F, compare_op: 4 | 8, ..rgba8 };
    let blocks = Bind { format: GLES_TEXFMT_ETC2_RGB, bytes: 8 * 4 * 8, ..rgba8 };
    let lods = Bind { lod_set: 1, min_lod: 256, max_lod: 512, ..rgba8 };
    let planes = Bind { format: GLES_TEXFMT_RGBA32F, bytes: 32 * 16 * 16, owned: 1, ..rgba8 };
    type Case = (&'static str, Bind, fn(&mut Bind));
    let cases: [Case; 36] = [
        ("unit", rgba8, |t| t.unit = 1),
        ("format", rgba8, |t| t.format = GLES_TEXFMT_RGB565),
        ("type_", rgba8, |t| t.type_ = GLES_TEXTYPE_CUBE),
        ("base_level", rgba8, |t| t.base_level = 1),
        ("layers", volume, |t| t.layers = 8),
        ("lod_set", lods, |t| t.lod_set = 0),
        ("owned", rgba8, |t| t.owned = 1),
        ("owned, of a 128-bit class", planes, |t| t.owned = 0),
        ("base_gpu", rgba8, |t| t.base_gpu += 0x1000),
        ("base_gpu, of a 128-bit class", planes, |t| t.base_gpu += 0x1000),
        ("width", rgba8, |t| t.width = 31),
        ("height", rgba8, |t| t.height = 15),
        ("stride_texels", rgba8, |t| t.stride_texels = 64),
        ("bytes", blocks, |t| t.bytes += 64),
        ("linear_filter", rgba8, |t| t.linear_filter = 1),
        ("min_linear", rgba8, |t| t.min_linear = 1),
        ("mip_filter", rgba8, |t| t.mip_filter = 2),
        ("mip_levels", rgba8, |t| t.mip_levels = 2),
        ("wrap_s", rgba8, |t| t.wrap_s = GLES_WRAP_CLAMP_TO_EDGE),
        ("wrap_t", rgba8, |t| t.wrap_t = GLES_WRAP_CLAMP_TO_EDGE),
        ("wrap_r", volume, |t| t.wrap_r = GLES_WRAP_CLAMP_TO_EDGE),
        ("bgra", rgba8, |t| t.bgra = 1),
        ("incomplete", rgba8, |t| t.incomplete = 1),
        ("no_alpha", rgba8, |t| t.no_alpha = 1),
        ("compare_op, the function", depth, |t| t.compare_op = 1 | 8),
        ("compare_op, the mode", depth, |t| t.compare_op = 16 | 8),
        ("depth_luminance", depth, |t| t.depth_luminance = 1),
        ("swizzle[0]", rgba8, |t| t.swizzle[0] = GLES_SWIZZLE_ONE),
        ("swizzle[1]", rgba8, |t| t.swizzle[1] = GLES_SWIZZLE_ONE),
        ("swizzle[2]", rgba8, |t| t.swizzle[2] = GLES_SWIZZLE_ONE),
        ("swizzle[3]", rgba8, |t| t.swizzle[3] = GLES_SWIZZLE_ONE),
        ("min_lod", lods, |t| t.min_lod = 300),
        ("max_lod", lods, |t| t.max_lod = 600),
        ("max_lod, negative", lods, |t| t.max_lod = -300),
        ("base_level, of an owned texture", Bind { owned: 1, ..rgba8 }, |t| t.base_level = 1),
        ("width, of an owned texture", Bind { owned: 1, ..rgba8 }, |t| t.width = 64),
    ];
    let sh = [&ShcShader::ZERO; 2];
    with_backend(|| {
        for (what, base, change) in cases {
            let mut other = base;
            change(&mut other);
            /* as the fragment stage's binding and as the vertex stage's */
            for vertex in [false, true] {
                let mut rig = TexRig::new();
                let mut emit = |t: &Bind| {
                    let t = core::slice::from_ref(t);
                    let words = if vertex { rig.emit(sh, &[], t) } else { rig.emit(sh, t, &[]) };
                    rig.meaning(&words)
                };
                let first = emit(&base);
                assert!(!first.is_empty(), "{what}: the first draw writes the group");
                assert_eq!(emit(&base), [], "{what}: unchanged, nothing written");
                let second = emit(&other);
                assert!(!second.is_empty(), "{what} (vertex {vertex}): changed, and the group is not written");
                assert_ne!(first, second, "{what} (vertex {vertex}): the words are new");
                assert_eq!(emit(&other), [], "{what}: unchanged, nothing written");
                assert_eq!(emit(&base), first, "{what}: changed back, the first words again");
            }
        }
    });
}

/// The rest of the key: another shader (it declares a sampler with nothing
/// bound, which takes a slot), the counts, and the stage a binding is on.
#[test]
fn the_texture_key_holds_the_shaders_and_the_stages_counts() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sampler = [ShcUniform { dword_off: SHC_UNIFORM_NO_BLOCK, binding: 1, array_len: 1, ..ShcUniform::ZERO }];
    let plain = ShcShader::ZERO;
    let declares = ShcShader { uniforms: sampler.as_ptr(), num_uniforms: 1, ..ShcShader::ZERO };
    let (a, b) = (rgba8_bind(), GlesTextureBind { unit: 1, ..rgba8_bind() });
    with_backend(|| {
        let mut rig = TexRig::new();
        let mut last = Vec::new();
        type Step<'a> = (&'a str, [&'a ShcShader; 2], &'a [GlesTextureBind], &'a [GlesTextureBind]);
        let steps: [Step; 7] = [
            ("one binding", [&plain, &plain], &[a], &[]),
            ("the fragment shader declares another sampler", [&plain, &declares], &[a], &[]),
            ("the vertex shader does", [&declares, &plain], &[a], &[]),
            ("two bindings", [&plain, &plain], &[a, b], &[]),
            ("one a stage", [&plain, &plain], &[a], &[b]),
            ("the vertex stage alone", [&plain, &plain], &[], &[b]),
            ("none", [&plain, &plain], &[], &[]),
        ];
        for (what, sh, fs, vs) in steps {
            let words = rig.emit(sh, fs, vs);
            let now = rig.meaning(&words);
            assert!(!now.is_empty(), "{what}: written");
            assert_ne!(now, last, "{what}: other words");
            assert!(rig.emit(sh, fs, vs).is_empty(), "{what}: unchanged, nothing written");
            last = now;
        }
        /* as many bindings as the hardware has slots: the key has room (a
         * hit builds no descriptor) */
        let all: Vec<GlesTextureBind> = (0..16).map(|unit| GlesTextureBind { unit, ..a }).collect();
        rig.emit([&plain; 2], &all, &all);
        dedup::set_verify(false);
        dedup::reset_counts();
        let again = rig.emit([&plain; 2], &all, &all);
        dedup::set_verify(true);
        assert_eq!((again.len(), dedup::descriptor_counts()), (0, (0, 0)), "32 bindings have a key");
    });
}

/// With the key hits unchecked, as in a product build: an equal binding, and
/// one with other stamps or another CPU view, builds no descriptor. One whose
/// depth is sampled from a depth surface has no key: its descriptor is built
/// at every draw (and found kept).
#[test]
fn an_unchanged_bind_builds_no_descriptor_and_a_depth_surfaces_has_no_key() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sh = [&ShcShader::ZERO; 2];
    let base = rgba8_bind();
    let texel = 0u32;
    let stamped = GlesTextureBind { content_gen: 7, target_kick: 9, cpu: &raw const texel as *const c_void, ..base };
    let surface = GlesTextureBind { format: GLES_TEXFMT_R32F, depth_id: 0x4000_0001, ..base };
    let built = with_backend(|| {
        dedup::set_verify(false);
        let built = [(base, base), (base, stamped), (surface, surface)].map(|(first, second)| {
            let mut rig = TexRig::new();
            rig.emit(sh, &[first], &[]);
            dedup::reset_counts();
            let words = rig.emit(sh, &[second], &[]);
            (words.len(), dedup::counts(), dedup::descriptor_counts())
        });
        dedup::set_verify(true);
        built
    });
    assert_eq!(built[0], (0, (0, 1), (0, 0)), "an equal binding: skipped by its key");
    assert_eq!(built[1], (0, (0, 1), (0, 0)), "no word reads the stamps or the CPU view");
    assert_eq!(built[2], (0, (0, 1), (0, 1)), "a depth surface's: built, and skipped by its words");
}

/// The verify mode covers a key made apart from its words
/// (`dedup::look_up`, `dedup::write_found`): an equal key with other words
/// panics.
#[test]
fn verify_catches_a_texture_key_that_misses_an_input() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut buf = vec![0u32; 64];
    let mut w = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: 64, overflow: false };
    dedup::set_enabled(true);
    let mut write = |v: u32| {
        let found = dedup::look_up(Group::Textures, |k| {
            k.u32(1);
            true
        });
        dedup::write_found(&mut w, Group::Textures, found, |c| {
            c.state(GC_VS_SAMPLER_BASE, v);
            true
        });
        found
    };
    assert_eq!(write(1), dedup::Found::New(Some(1)));
    assert_eq!(write(1), dedup::Found::Check, "a hit is checked in this build");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(2)));
    dedup::invalidate();
    let text = caught.expect_err("other words under an equal key").downcast::<String>().expect("a message");
    assert!(text.contains("Textures"), "{text}");
}

/* ---- the groups -------------------------------------------------------------------- */

/// The unit itself: equal words are skipped, different words written and
/// kept, and [`dedup::invalidate`] makes the next one written whatever it is.
#[test]
fn equal_words_are_skipped_and_different_ones_written() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut buf = vec![0u32; 256];
    let mut w = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: 256, overflow: false };
    dedup::set_enabled(true);
    dedup::reset_counts();
    let pe = |c: &mut GcCmd, v: u32| {
        c.state(GC_PE_DEPTH_CONFIG, v);
        c.state(GC_PE_ALPHA_CONFIG, 7);
    };
    dedup::group(&mut w, Group::Pe, |c| pe(c, 1));
    assert_eq!(w.used, 4, "the first time: written");
    dedup::group(&mut w, Group::Pe, |c| pe(c, 1));
    assert_eq!(w.used, 4, "the same words: skipped");
    dedup::group(&mut w, Group::Raster, |c| c.state(GC_PA_CONFIG, 1));
    assert_eq!(w.used, 6, "another group is its own");
    dedup::group(&mut w, Group::Pe, |c| pe(c, 2));
    assert_eq!(w.used, 10, "one word different: the group again, whole");
    assert_eq!(
        &buf[6..10],
        &[load_state(GC_PE_DEPTH_CONFIG, 1, false), 2, load_state(GC_PE_ALPHA_CONFIG, 1, false), 7]
    );
    dedup::group(&mut w, Group::Pe, |c| pe(c, 2));
    assert_eq!(w.used, 10);
    dedup::invalidate();
    dedup::group(&mut w, Group::Pe, |c| pe(c, 2));
    assert_eq!(w.used, 14, "forgotten: written again");
    /* what a group returns comes back whether it was written or not */
    assert!(dedup::group(&mut w, Group::Pe, |c| {
        pe(c, 2);
        true
    }));
    assert_eq!(dedup::counts(), (4, 3), "four written, three skipped");
    dedup::set_enabled(false);
    dedup::group(&mut w, Group::Pe, |c| pe(c, 2));
    assert_eq!(w.used, 18, "off: written every time");
    dedup::set_enabled(true);
    dedup::group(&mut w, Group::Pe, |c| pe(c, 2));
    assert_eq!(w.used, 22, "on again: nothing known, written");
    /* a stream with no room: nothing kept, so the words are written again
     * where there is room */
    let mut tiny = vec![0u32; 2];
    let mut t = GcCmd { words: tiny.as_mut_ptr(), used: 0, cap: 2, overflow: false };
    dedup::invalidate();
    dedup::group(&mut t, Group::Pe, |c| pe(c, 3));
    assert!(t.overflow && t.used == 0, "did not fit: nothing written");
    dedup::group(&mut w, Group::Pe, |c| pe(c, 3));
    assert_eq!(w.used, 26, "not kept: written");
}

/// Two identical draws in one stream: every group once, the flushes, the
/// stalls and the prefetches twice.
#[test]
fn two_identical_draws_write_the_state_once() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_backend(|| {
        flat_setup();
        draw();
        dedup::reset_counts();
        draw();
        assert_eq!(dedup::counts(), (0, GROUPS as u32), "the second draw: every group equal, none written");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        assert_eq!(kicks.len(), 1, "one stream");
        let s = &kicks[0];
        assert_eq!(draws(s), 2);
        assert_eq!(group_writes(s), every_group(1), "every group written once");
        for r in EVERY_DRAW {
            assert_eq!(writes(s, r), 2, "register 0x{r:x} at both draws");
        }
        let regs = draw_regs(s);
        assert_eq!(regs[0], regs[1], "the second draw sees the first one's registers");
    });
}

/// A draw with one state changed writes that group and no other.
#[test]
fn one_changed_state_writes_only_its_group() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    type Change = fn(GLuint);
    /* each change is plain GL calls on the current context (the unsafe
     * blocks below) */
    let cases: [(&str, Change, Group, u32); 4] = [
        (
            "blending",
            |_| unsafe {
                glEnable(GL_BLEND);
                glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            },
            Group::Pe,
            GC_PE_ALPHA_CONFIG,
        ),
        ("the viewport", |_| unsafe { glViewport(8, 8, 32, 32) }, Group::Raster, GC_PA_VIEWPORT_SCALE_X),
        ("a uniform", |p| set_colour(p, [1.0, 0.0, 0.0, 1.0]), Group::Program, GC_VS_INST_ADDR),
        (
            "the vertex streams",
            |_| unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, 16 as *const c_void) },
            Group::Streams,
            STREAMS,
        ),
    ];
    for (what, change, group, reg) in cases {
        with_backend(|| {
            let p = flat_setup();
            draw();
            change(p);
            no_error(what);
            dedup::reset_counts();
            draw();
            assert_eq!(dedup::counts(), (1, GROUPS as u32 - 1), "{what}: one group written, the others skipped");
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            let kicks = take_kicks();
            assert_eq!(kicks.len(), 1, "{what}: one stream");
            let s = &kicks[0];
            let want: Vec<(Group, usize)> =
                GROUP_REGS.iter().map(|&(g, _)| (g, if g == group { 2 } else { 1 })).collect();
            assert_eq!(group_writes(s), want, "{what}: {group:?} written again, nothing else");
            assert_eq!(writes(s, reg), 2, "{what}: register 0x{reg:x} at both draws");
        });
    }
}

/// Each path that forgets the groups makes the next draw write all of them.
#[test]
fn each_invalidating_path_writes_every_group_again() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    /* a new stream: glFlush between the draws */
    with_backend(|| {
        flat_setup();
        draw();
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        draw();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        assert_eq!(kicks.len(), 2, "two streams");
        for (k, s) in kicks.iter().enumerate() {
            assert_eq!(group_writes(s), every_group(1), "stream {k}: every group");
        }
    });
    /* a CPU read of an owned depth image the frame being recorded writes
     * (`read_texels`; the binding names that kick): the read waits for the
     * kick, which ends the stream, so the draw after it is the first of a
     * new one */
    with_backend(|| {
        flat_setup();
        draw();
        let layout = owned::depth_layout(owned::Kind::Tex2D, 64, 64, 1, 1).expect("a depth layout");
        let mut storage = vec![0u32; layout.bytes as usize / 4];
        let image = GlesTextureBind {
            format: GLES_TEXFMT_D24S8,
            owned: GLES_TEXBIND_OWNED_DEPTH,
            base_gpu: 0x7f00_0000,
            cpu: storage.as_mut_ptr().cast(),
            bytes: layout.bytes,
            width: 64,
            height: 64,
            stride_texels: 64,
            mip_levels: 1,
            layers: 1,
            target_kick: gc_kick_id(),
            ..GlesTextureBind::ZERO
        };
        let r = TexelRect { level: 0, layer: 0, x: 0, y: 0, w: 64, h: 64, aspect: TexelAspect::Depth };
        let mut texels = vec![-1.0f32; 64 * 64];
        // SAFETY: 64 rows of 64 floats; the binding's storage is `storage`.
        unsafe { read_texels(&image, &r, texels.as_mut_ptr().cast(), 64 * 4) };
        assert!(texels.iter().all(|z| *z == 0.0), "the image's words were read");
        dedup::reset_counts();
        draw();
        assert_eq!(dedup::counts(), (GROUPS as u32, 0), "after the depth read: every group written");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        assert_eq!(kicks.len(), 2, "two streams: the read ended the first");
        for (k, s) in kicks.iter().enumerate() {
            assert_eq!(group_writes(s), every_group(1), "stream {k}: every group");
        }
    });
    /* the skip switched off and back on, inside one stream */
    with_backend(|| {
        flat_setup();
        draw();
        dedup::set_enabled(false);
        draw();
        dedup::set_enabled(true);
        dedup::reset_counts();
        draw();
        assert_eq!(dedup::counts(), (GROUPS as u32, 0), "switched back on: every group written");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        assert_eq!(group_writes(&kicks[0]), every_group(3), "every group at every draw");
    });
    /* the mipmap chain's kicks: the draw after them writes every group */
    with_backend(|| {
        let sampled = texture(64, 64, Some(&vec![0x5au8; 64 * 64 * 4]));
        let p = flat_setup();
        draw();
        draw();
        let made = mip_chains();
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, sampled);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
            glGenerateMipmap(GL_TEXTURE_2D);
        }
        no_error("glGenerateMipmap");
        assert_eq!(mip_chains(), made + 1, "the GPU made the chain");
        set_colour(p, [0.25, 0.5, 0.75, 1.0]);
        draw();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        /* the two draws, the chain's one stream (a draw a level above 0,
         * 64 -> 1: six), the draw */
        assert_eq!(kicks.len(), 3, "the draws' stream, the chain's, the draw's");
        assert_eq!((draws(&kicks[0]), draws(&kicks[1]), draws(&kicks[2])), (2, 6, 1));
        for k in [0, 2] {
            assert_eq!(group_writes(&kicks[k]), every_group(1), "stream {k}: every group, once");
        }
        /* the chain's first level writes every group, the later levels only
         * those whose words changed */
        for (g, n) in group_writes(&kicks[1]) {
            assert!((1..=6).contains(&n), "the chain's stream: {g:?} written {n} times");
        }
    });
}

/* ---- what a shader reads of uniform buffers ------------------------------------------ */

/// A fragment colour from a uniform block; [`FLAT_FS`] has none.
#[cfg(not(feature = "report-es2"))]
const BLOCK_VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
#[cfg(not(feature = "report-es2"))]
const BLOCK_FS: &str = "#version 300 es\nprecision mediump float;\nlayout(std140) uniform B { vec4 k; };\n\
                        out vec4 o;\nvoid main() { o = k; }\n";

/// The words of the block's buffer, which no other allocation starts with.
#[cfg(not(feature = "report-es2"))]
const BLOCK_WORDS: [u32; 4] = [0x3e11_1111, 0x3e22_2222, 0x3e33_3333, 0x3e44_4444];

/// A buffer of [`BLOCK_WORDS`] at uniform binding 0; its storage's GPU
/// address, which a draw reads the block from in place.
#[cfg(not(feature = "report-es2"))]
fn block_buffer() -> u32 {
    let mut buf: GLuint = 0;
    // SAFETY: plain GL calls; the words outlive the upload.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_UNIFORM_BUFFER, buf);
        glBufferData(GL_UNIFORM_BUFFER, 16, BLOCK_WORDS.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glBindBufferBase(GL_UNIFORM_BUFFER, 0, buf);
    }
    no_error("the block's buffer");
    with_platform(|p| {
        let held: Vec<u64> =
            p.allocs.keys().copied().filter(|&gpu| read_words(&p.allocs, gpu, 4) == BLOCK_WORDS).collect();
        assert_eq!(held.len(), 1, "one allocation holds the block: {held:x?}");
        u32::try_from(held[0]).expect("a 32-bit address")
    })
}

/// Link `p` again with `fs`.
#[cfg(not(feature = "report-es2"))]
fn relink(p: GLuint, vs: &str, fs: &str) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut old = [0 as GLuint; 2];
        let mut n = 0;
        glGetAttachedShaders(p, 2, &mut n, old.as_mut_ptr());
        for &s in &old[..n as usize] {
            glDetachShader(p, s);
        }
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "relink failed");
        glUseProgram(p);
    }
    no_error("the relink");
}

/// Of each draw of the stream: is `gpu` among the words loaded for it since
/// the draw before? (A draw that follows one of the same program loads none.)
#[cfg(not(feature = "report-es2"))]
fn draws_naming(words: &[u32], gpu: u32) -> Vec<bool> {
    let named = core::cell::Cell::new(false);
    let mut out = Vec::new();
    walk(words, |_, v| named.set(named.get() || v == gpu), || out.push(named.replace(false)));
    out
}

/// A program with a uniform block and one without, in turn in one stream,
/// then each relinked as the other: each draw of a block program loads the
/// block's address, and each shader is searched once, not at every draw.
#[test]
#[cfg(not(feature = "report-es2"))]
fn what_a_shader_reads_of_uniform_buffers_is_searched_once_a_stream() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_backend(|| {
        render_target();
        quad_buffer();
        let block = block_buffer();
        let with = program(BLOCK_VS, BLOCK_FS);
        let without = program(FLAT_VS, FLAT_FS);
        let turn = |p: GLuint| {
            // SAFETY: a plain GL call.
            unsafe { glUseProgram(p) };
            draw();
        };
        /* the kept answer is what the draw goes by, not a search beside it */
        dedup::set_verify(false);
        dedup::reset_counts();
        for _ in 0..3 {
            turn(with);
            turn(without);
        }
        let (found, kept) = dedup::ubo_counts();
        assert_eq!((found, kept), (4, 8), "two stages of two programs, then kept");
        /* relinked inside the stream, both ways */
        relink(with, FLAT_VS, FLAT_FS);
        draw();
        relink(without, BLOCK_VS, BLOCK_FS);
        draw();
        turn(with);
        turn(without);
        let (found, kept) = dedup::ubo_counts();
        assert_eq!((found, kept), (8, 12), "each new link searched once");
        dedup::set_verify(true);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let kicks = take_kicks();
        assert_eq!(kicks.len(), 1, "one stream");
        assert_eq!(
            draws_naming(&kicks[0], block),
            [true, false, true, false, true, false, false, true, false, true],
            "the block's address 0x{block:x} goes with the block program's draws"
        );
        /* a new stream forgets the answers */
        dedup::reset_counts();
        draw();
        assert_eq!(dedup::ubo_counts(), (2, 0), "searched again in the next stream");
    });
}

/* ---- what it saves ------------------------------------------------------------------- */

const MVP_VS: &str = "uniform mat4 m;\nattribute vec4 p;\nvoid main() { gl_Position = m * p; }\n";

/// What a glDrawElements costs on the host, the GL core and this back end
/// together, in the shape of glmark2 `ideas:speed=duration` (scene-ideas
/// `lamp.cc`, `table.cc`): 190 triangle strips a frame out of one element
/// buffer at a new offset each, the uniforms changed once per object (every
/// 19 draws). Printed, not asserted, with the skip off and on, in the same
/// binary; run it with `--release --nocapture`:
///
/// ```text
/// cargo test --release --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_state_dedup time_ -- --nocapture
/// ```
#[test]
fn time_ideas_shaped_draws_with_and_without_the_skip() {
    const FRAMES: usize = 200;
    const DRAWS: usize = 190;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let indices: Vec<u16> = (0..DRAWS as u16 * 4).map(|i| i % 4).collect();
    let run = |on: bool| -> (f64, usize) {
        with_backend(|| {
            dedup::set_enabled(on);
            render_target();
            quad_buffer();
            let p = program(MVP_VS, FLAT_FS);
            let mut ebo: GLuint = 0;
            let mut best = f64::MAX;
            let mut words = 0;
            // SAFETY: plain GL calls; `indices` outlives them.
            unsafe {
                glDisableVertexAttribArray(1);
                glUseProgram(p);
                let m = glGetUniformLocation(p, c"m".as_ptr());
                glGenBuffers(1, &mut ebo);
                glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
                glBufferData(
                    GL_ELEMENT_ARRAY_BUFFER,
                    (indices.len() * 2) as GLsizeiptr,
                    indices.as_ptr() as *const c_void,
                    GL_STATIC_DRAW,
                );
                let mut mat = [0.0f32; 16];
                for frame in 0..FRAMES {
                    let t = std::time::Instant::now();
                    for i in 0..DRAWS {
                        if i % 19 == 0 {
                            let s = 0.5 + (i + frame) as f32 * 1e-3;
                            mat[0] = s;
                            mat[5] = s;
                            mat[10] = 1.0;
                            mat[15] = 1.0;
                            yakogl::gl::program::glUniformMatrix4fv(m, 1, 0, mat.as_ptr());
                            set_colour(p, [s, 0.5, 0.25, 1.0]);
                        }
                        glDrawElements(GL_TRIANGLE_STRIP, 4, GL_UNSIGNED_SHORT, (i * 8) as *const c_void);
                    }
                    let us = t.elapsed().as_secs_f64() * 1e6 / DRAWS as f64;
                    glFlush();
                    /* the first frames build the caches either way */
                    if frame >= 10 {
                        best = best.min(us);
                    }
                }
                no_error("the timed draws");
            }
            let kicks = take_kicks();
            if let Some(k) = kicks.last() {
                words = k.len();
            }
            (best, words)
        })
    };
    /* the key hits unchecked, as in a product build */
    dedup::set_verify(false);
    let (mut off, mut on) = ((f64::MAX, 0), (f64::MAX, 0));
    for _ in 0..5 {
        let o = run(false);
        let n = run(true);
        off = (off.0.min(o.0), o.1);
        on = (on.0.min(n.0), n.1);
    }
    dedup::set_verify(true);
    println!(
        "ideas-shaped glDrawElements, best frame of {FRAMES} x {DRAWS}, 5 runs: {:.3} us a draw with every group \
         written ({} stream words a frame), {:.3} us with the skip ({} words a frame)",
        off.0, off.1, on.0, on.1
    );
}

/* ---- the same pictures --------------------------------------------------------------- */

/// glmark2's kinds of state changes in one sequence, with the skip `on` or
/// off: the streams submitted.
fn mixed_sequence(on: bool) -> (Vec<Vec<u32>>, Vec<Descriptors>) {
    with_backend(|| {
        dedup::set_enabled(on);
        render_target();
        let vbo = quad_buffer();
        let flat = program(FLAT_VS, FLAT_FS);
        let varying = program(VARYING_VS, VARYING_FS);
        let tex = program(TEX_VS, TEX_FS);
        let texels: Vec<u8> = (0..32 * 32 * 4).map(|i| (i * 7 % 251) as u8).collect();
        let sampled = texture(32, 32, Some(&texels));
        let mut ebo: GLuint = 0;
        // SAFETY: plain GL calls; the arrays are statics or live locals.
        unsafe {
            glGenBuffers(1, &mut ebo);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
            glBufferData(
                GL_ELEMENT_ARRAY_BUFFER,
                core::mem::size_of_val(&INDICES) as GLsizeiptr,
                INDICES.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );

            glClearColor(0.1, 0.2, 0.3, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glUseProgram(flat);
            set_colour(flat, [1.0, 0.0, 0.0, 1.0]);
            draw();
            draw();
            set_colour(flat, [0.0, 1.0, 0.0, 0.5]);
            draw();
            glEnable(GL_BLEND);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            draw();
            glViewport(8, 8, 32, 32);
            draw();
            glUseProgram(varying);
            draw();
            draw();
            glEnable(GL_SCISSOR_TEST);
            glScissor(4, 4, 40, 40);
            draw();
            glDisable(GL_BLEND);
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 6 as *const c_void);
            /* client arrays and client indices: copies in the frame arena */
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, QUAD[16..].as_ptr() as *const c_void);
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
            glDisable(GL_SCISSOR_TEST);
            glViewport(0, 0, 64, 64);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
            glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, (16 * 4) as *const c_void);
            /* a texture with a GPU-made chain, then sampled */
            glBindTexture(GL_TEXTURE_2D, sampled);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
            glGenerateMipmap(GL_TEXTURE_2D);
            glUseProgram(tex);
            glUniform1i(glGetUniformLocation(tex, c"s".as_ptr()), 0);
            glDisableVertexAttribArray(1);
            draw();
            draw();
            glFlush();
            glEnableVertexAttribArray(1);
            glUseProgram(flat);
            draw();
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
            draw();
            glClear(GL_COLOR_BUFFER_BIT);
            draw();
            glDisable(GL_DEPTH_TEST);
            glUseProgram(varying);
            draw();
            glFinish();
        }
        no_error("the mixed sequence");
        take_kicks_and_descriptors()
    })
}

/// Every draw of the mixed sequence sees the registers it sees with every
/// group written at every draw, in the same streams; the streams are shorter.
/// A slot's descriptor address is compared by the descriptor's words: with
/// the skip an unchanged descriptor keeps its first copy (dedup.rs
/// `descriptor`), without it each draw has its own.
#[test]
fn every_draw_sees_the_registers_it_did_with_every_group_written() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    /* once to settle what the library keeps across runs */
    let _ = mixed_sequence(true);
    let (all, all_descs) = mixed_sequence(false);
    let (skipped, skipped_descs) = mixed_sequence(true);
    assert_eq!(all.len(), skipped.len(), "the same streams");
    let (mut n, mut words_all, mut words_skipped) = (0, 0, 0);
    for (k, (a, s)) in all.iter().zip(&skipped).enumerate() {
        let (ra, rs) = (draw_regs(a), draw_regs(s));
        assert_eq!(ra.len(), rs.len(), "stream {k}: the same draws");
        for (i, (x, y)) in ra.iter().zip(&rs).enumerate() {
            let same = |r: u32| match (x.get(&r), y.get(&r)) {
                (Some(&va), Some(&vs)) if is_descriptor_addr(r) => {
                    let (da, ds) = (all_descs[k].get(&va), skipped_descs[k].get(&vs));
                    da.is_some_and(|d| !d.is_empty()) && da == ds
                }
                (va, vs) => va == vs,
            };
            let differ: Vec<_> = x
                .keys()
                .chain(y.keys())
                .filter(|&&r| !same(r))
                .map(|r| (*r, x.get(r).copied(), y.get(r).copied()))
                .collect();
            assert!(differ.is_empty(), "stream {k} draw {i}: (register, every group, skipped) {differ:x?}");
        }
        n += ra.len();
        words_all += a.len();
        words_skipped += s.len();
    }
    assert!(n >= 20, "the sequence draws ({n})");
    assert!(words_skipped < words_all, "the skip shortens the streams: {words_skipped} words against {words_all}");
    println!("mixed sequence: {n} draws, {words_skipped} stream words with the skip, {words_all} without");
}
