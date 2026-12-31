// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A draw whose program has no sampler does no sampler or depth-texture work
//! (`has_samplers`, `has_layered_samplers`, fixed at link), and the back end
//! is handed what it was. Draws with and without samplers alternate here: a
//! depth texture a draw rendered, a 2D array, a vertex-stage sampler, and
//! relinks that add a sampler and take it away again.
//!
//! - a draw without samplers hands over no texture binding of either stage,
//!   also right after a draw that had some, and resolves no depth;
//! - a draw with samplers hands over the textures bound now, a sampled depth
//!   resolved first (V3D, PowerVR; the GC7000 samples its own storage) and an
//!   array's layer count in the uniform block.
//!
//! The back end is a stand-in that records what it is handed; the EGL and the
//! GL core are the real ones.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_no_sampler_draw
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_no_sampler_draw
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_no_sampler_draw
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d")
))]

use core::ffi::{c_char, c_void};
use core::ptr::{null, null_mut};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use yakogl::backend::{self, GlesDraw, GlesTextureBind, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ---------------------------------- */

/// One texture binding as handed over.
#[derive(Debug, Clone, PartialEq)]
struct Bind {
    unit: u8,
    base_gpu: u64,
    size: (u32, u32),
    layers: u16,
    depth_id: u32,
}

impl Bind {
    fn of(t: &GlesTextureBind) -> Bind {
        Bind { unit: t.unit, base_gpu: t.base_gpu, size: (t.width, t.height), layers: t.layers, depth_id: t.depth_id }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Got {
    fs: Vec<Bind>,
    vs: Vec<Bind>,
    /// The fragment stage's uniform block, the host's copy.
    fs_block: Vec<u32>,
}

impl Got {
    fn of(d: &GlesDraw) -> Got {
        let fs_block = if d.fs_uniform_cpu.is_null() {
            Vec::new()
        } else {
            // SAFETY: the draw's block is `fs_uniform_dwords` dwords.
            unsafe { core::slice::from_raw_parts(d.fs_uniform_cpu.cast::<u32>(), d.fs_uniform_dwords.into()) }.to_vec()
        };
        Got {
            fs: d.textures[..d.num_textures.into()].iter().map(Bind::of).collect(),
            vs: d.vs_textures[..d.num_vs_textures.into()].iter().map(Bind::of).collect(),
            fs_block,
        }
    }
}

#[derive(Default)]
struct Fake {
    draws: Vec<Got>,
    kicks: u32,
    depth_resolves: u32,
}

static FAKE: Mutex<Fake> = Mutex::new(Fake { draws: Vec::new(), kicks: 0, depth_resolves: 0 });

fn fake<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
    f(&mut FAKE.lock().unwrap_or_else(|e| e.into_inner()))
}

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// Zeroed memory, kept for the process: no address comes twice.
fn host_memory(size: usize) -> u64 {
    Box::leak(vec![0u64; size.div_ceil(8) + 512].into_boxed_slice()).as_ptr().addr().next_multiple_of(4096) as u64
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = host_memory(size);
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p, phys: p, size, impl_: p as *mut c_void } };
    0
}

unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}

unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = phys as *mut c_void;
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p, gpu: phys, phys, size, impl_: p } };
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn m_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: Some(m_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: Some(m_present),
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

unsafe extern "C" fn b_init() -> i32 {
    0
}

unsafe extern "C" fn b_heap_base(heap: u32) -> u64 {
    match heap {
        GLES_HEAP_SHADER => 0x1000_0000,
        GLES_HEAP_PROGRAM => 0x2000_0000,
        _ => 0x4000_0000,
    }
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a valid draw.
    let got = Got::of(unsafe { &*d });
    fake(|f| f.draws.push(got));
    0
}

unsafe extern "C" fn b_depth_resolve(_id: u32, _dst: *mut f32, _w: u32, _h: u32, _pitch: u32) -> i32 {
    fake(|f| f.depth_resolves += 1);
    0
}

unsafe extern "C" fn b_flush() -> i32 {
    fake(|f| f.kicks += 1);
    0
}

unsafe extern "C" fn b_finish_previous() -> i32 {
    0
}

unsafe extern "C" fn b_kick_id() -> u32 {
    fake(|f| f.kicks + 1)
}

/// The GPU is done with a kick as soon as it is submitted.
unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    fake(|f| id > f.kicks)
}

/// The GC7000's storage layouts (`hooks::owned_layout`) are in force only for a
/// table of its name.
#[cfg(feature = "gpu-vivante")]
static BACKEND: YakoglBackend = YakoglBackend { name: yakogl::vivante::backend::yakogl_backend_vivante.name, ..TABLE };
#[cfg(not(feature = "gpu-vivante"))]
static BACKEND: YakoglBackend = TABLE;

const TABLE: YakoglBackend = YakoglBackend {
    name: c"gl_no_sampler_draw".as_ptr(),
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_flush),
    finish: Some(b_flush),
    finish_previous: Some(b_finish_previous),
    kick_id: Some(b_kick_id),
    kick_pending: Some(b_kick_pending),
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: Some(b_depth_resolve),
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/* ---- the application ------------------------------------------------------ */

/// The EGL state, the tables and the fake are the process's: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

const W: u32 = 32;
const H: u32 = 16;

struct App {
    dpy: EGLDisplay,
    _serial: MutexGuard<'static, ()>,
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

impl App {
    /// An ES 3.0 context on a window, current, with a triangle's vertex array.
    fn new() -> App {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        fake(|f| *f = Fake::default());
        #[rustfmt::skip]
        let want = [
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_SAMPLES, 0,
            EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
        ];
        let attribs = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let mut win = GlesNativeWindow {
            phys: host_memory((W * H * 4) as usize),
            width: W,
            height: H,
            stride_bytes: W * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888,
        };
        // SAFETY: one test at a time (SERIAL); the tables are static; every
        // pointer passed is live for its call.
        let dpy = unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let dpy = eglGetDisplay(null_mut());
            assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
            let (mut cfg, mut n) = (null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
            let ctx = eglCreateContext(dpy, cfg, null_mut(), attribs.as_ptr());
            let s = eglCreateWindowSurface(dpy, cfg, &mut win, null());
            assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1);
            let mut vbo = 0;
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(GL_ARRAY_BUFFER, 36, [0f32; 9].as_ptr() as *const c_void, GL_STATIC_DRAW);
            glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, null());
            glEnableVertexAttribArray(0);
            dpy
        };
        no_error("the context");
        App { dpy, _serial: serial }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: as in `new`. It destroys the surfaces and contexts left.
        unsafe { eglTerminate(self.dpy) };
    }
}

fn compile(kind: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(kind);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), null());
        glCompileShader(s);
        s
    }
}

/// Attach `vs` and `fs` to `p` in place of what it holds, and link it.
fn relink(p: GLuint, vs: &str, fs: &str) {
    let (mut n, mut old, mut ok) = (0, [0; 2], 0);
    // SAFETY: plain GL calls; room for the two shaders a program holds.
    unsafe {
        glGetAttachedShaders(p, 2, &mut n, old.as_mut_ptr());
        for &s in &old[..n as usize] {
            glDetachShader(p, s);
        }
        glAttachShader(p, compile(GL_VERTEX_SHADER, vs));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    }
    assert_eq!(ok, 1, "the program did not link: {vs} {fs}");
    no_error("the link");
}

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: a plain GL call.
    let p = unsafe { glCreateProgram() };
    relink(p, vs, fs);
    p
}

const VS: &str = "#version 300 es\nin vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n";
const PLAIN: &str = "#version 300 es\nprecision mediump float;\nuniform vec4 u;\nout vec4 o;\n\
                     void main() { o = u; }\n";
const SAMPLED: &str = "#version 300 es\nprecision mediump float;\nuniform sampler2D s;\nout vec4 o;\n\
                       void main() { o = texture(s, vec2(0.5)); }\n";
const ARRAY: &str = "#version 300 es\nprecision mediump float;\nprecision mediump sampler2DArray;\n\
                     uniform sampler2DArray s;\nout vec4 o;\nvoid main() { o = texture(s, vec3(0.5)); }\n";
const VS_SAMPLED: &str = "#version 300 es\nin vec3 a;\nuniform highp sampler2D s;\n\
                          void main() { gl_Position = vec4(a, 1.0) + texture(s, a.xy); }\n";

/// A draw with `p` into the bound framebuffer: what the back end was handed.
fn draw(p: GLuint) -> Got {
    let before = fake(|f| f.draws.len());
    // SAFETY: plain GL calls; the array reads the vertex buffer.
    unsafe {
        glUseProgram(p);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    no_error("the draw");
    fake(|f| {
        assert_eq!(f.draws.len(), before + 1, "one draw reached the back end");
        f.draws[before].clone()
    })
}

fn facts(p: GLuint) -> (bool, bool) {
    let c = context::current().unwrap();
    let p = c.program_ref(p).unwrap();
    (p.has_samplers, p.has_layered_samplers)
}

/// A draw with `p`, which has no sampler: nothing of textures goes along, and
/// no depth is resolved for it.
fn plain(p: GLuint, what: &str) {
    let resolves = fake(|f| f.depth_resolves);
    let got = draw(p);
    assert_eq!((got.fs, got.vs), (vec![], vec![]), "{what}");
    assert_eq!(fake(|f| f.depth_resolves), resolves, "{what}: nothing is resolved");
}

/// A new texture with a NEAREST filter, left bound to `target`.
fn texture(target: GLenum) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    t
}

fn rgba(w: u32, h: u32) -> GLuint {
    let t = texture(GL_TEXTURE_2D);
    // SAFETY: a plain GL call with no pixels.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            null(),
        )
    };
    no_error("a texture");
    t
}

fn array(layers: u32) -> GLuint {
    let t = texture(GL_TEXTURE_2D_ARRAY);
    // SAFETY: a plain GL call with no pixels.
    unsafe {
        glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            GL_RGBA8 as GLint,
            4,
            4,
            layers as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            null(),
        )
    };
    no_error("an array texture");
    t
}

fn bind_2d(t: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, t) };
}

/// The storage of texture `t`.
fn gpu(t: GLuint) -> u64 {
    context::current().unwrap().texture_ref(t).unwrap().mem.gpu
}

/* ---- the draws ------------------------------------------------------------ */

#[test]
fn a_draw_without_samplers_after_one_with_them() {
    let _app = App::new();
    let (flat, sampled, vertex) = (program(VS, PLAIN), program(VS, SAMPLED), program(VS_SAMPLED, PLAIN));
    assert_eq!(facts(flat), (false, false));
    assert_eq!(facts(sampled), (true, false));
    assert_eq!(facts(vertex), (true, false));
    let (a, b) = (rgba(2, 2), rgba(8, 8));

    plain(flat, "before any texture draw");
    let got = draw(sampled);
    assert_eq!((got.fs.len(), got.vs.len()), (1, 0));
    assert_eq!((got.fs[0].base_gpu, got.fs[0].size), (gpu(b), (8, 8)));
    plain(flat, "after a fragment sampler");
    let got = draw(vertex);
    assert_eq!((got.fs.len(), got.vs.len()), (0, 1));
    assert_eq!(got.vs[0].base_gpu, gpu(b));
    plain(flat, "after a vertex sampler");
    /* what was bound while no draw looked is what the next one reads */
    bind_2d(a);
    let got = draw(sampled);
    assert_eq!((got.fs[0].base_gpu, got.fs[0].size), (gpu(a), (2, 2)));
    plain(flat, "at the end");
}

#[test]
fn a_rendered_depth_texture_between_draws_without_samplers() {
    let _app = App::new();
    let (flat, sampled) = (program(VS, PLAIN), program(VS, SAMPLED));
    let color = rgba(W, H);
    let depth = texture(GL_TEXTURE_2D);
    let mut fb = 0;
    // SAFETY: plain GL calls with no pixels; room for one name.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            W as GLsizei,
            H as GLsizei,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            null(),
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, color, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        glEnable(GL_DEPTH_TEST);
    }
    no_error("the depth framebuffer");

    /* twice: the second render must be noticed after draws that looked at no
     * texture */
    for round in 0..2 {
        // SAFETY: plain GL calls.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
        plain(flat, "the depth pass");
        // SAFETY: as above.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
        bind_2d(depth);
        plain(flat, "the depth bound, not sampled");
        let resolves = fake(|f| f.depth_resolves);
        let got = draw(sampled);
        assert_eq!(got.fs.len(), 1, "round {round}");
        assert_eq!((got.fs[0].base_gpu, got.fs[0].size), (gpu(depth), (W, H)), "round {round}");
        assert_eq!(got.fs[0].depth_id, 0, "round {round}: the stand-in's depth is sampled from the texels");
        /* the GC7000 rendered into the texture's own storage */
        let want = if cfg!(feature = "gpu-vivante") { 0 } else { 1 };
        assert_eq!(fake(|f| f.depth_resolves), resolves + want, "round {round}");
        plain(flat, "after the depth was sampled");
    }
}

#[test]
fn an_array_s_layer_count_after_draws_without_samplers() {
    let _app = App::new();
    let (flat, layered) = (program(VS, PLAIN), program(VS, ARRAY));
    assert_eq!(facts(layered), (true, true));
    let (three, five) = (array(3), array(5));
    for (t, layers) in [(five, 5u16), (three, 3)] {
        plain(flat, "before the array");
        // SAFETY: a plain GL call.
        unsafe { glBindTexture(GL_TEXTURE_2D_ARRAY, t) };
        let got = draw(layered);
        assert_eq!(got.fs.len(), 1);
        assert_eq!((got.fs[0].size.0, got.fs[0].layers), (4, layers));
        /* the PowerVR's shader reads the count from a hidden uniform (and
         * samples a copy of the array); the others read the stack itself */
        if cfg!(feature = "gpu-powervr") {
            assert!(got.fs_block.contains(&f32::from(layers).to_bits()), "{layers} layers: {:?}", got.fs_block);
        } else {
            assert_eq!(got.fs[0].base_gpu, gpu(t));
        }
    }
}

#[test]
fn a_relink_adds_a_sampler_and_takes_it_away() {
    let _app = App::new();
    let p = program(VS, PLAIN);
    let a = rgba(4, 4);
    for round in 0..2 {
        assert_eq!(facts(p), (false, false), "round {round}");
        plain(p, "linked without a sampler");
        relink(p, VS, SAMPLED);
        assert_eq!(facts(p), (true, false), "round {round}");
        let got = draw(p);
        assert_eq!(got.fs.len(), 1, "round {round}");
        assert_eq!(got.fs[0].base_gpu, gpu(a), "round {round}");
        relink(p, VS, ARRAY);
        assert_eq!(facts(p), (true, true), "round {round}");
        relink(p, VS_SAMPLED, PLAIN);
        let got = draw(p);
        assert_eq!((got.fs.len(), got.vs.len()), (0, 1), "round {round}");
        relink(p, VS, PLAIN);
    }
}
