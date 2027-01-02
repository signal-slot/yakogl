// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The targets a draw takes from its framebuffer are resolved once and kept
//! (`TargetRecord`, src/gl/draw.rs) until something they are resolved from
//! changes. Every such change happens here between two draws, and the draw
//! after it must reach the back end with the targets of the framebuffer as it
//! is then:
//!
//! - what the change is about is checked against the object it made (its
//!   storage's address, its size, the number of targets, ...);
//! - every target field of the draw is compared with those of a draw made
//!   after an image of an unrelated texture was specified, which makes every
//!   kept record stale: the kept targets are the ones resolved anew.
//!
//! What belongs to the draw and not to the framebuffer still happens for each
//! draw: a texture rendered into carries the kick of its last draw.
//!
//! The back end is a stand-in that records what it is handed; the EGL and the
//! GL core are the real ones.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_target_record
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_target_record
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_target_record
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

use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER, GLES_MAX_TARGETS};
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

/// Every field of a draw that its framebuffer decides.
#[derive(Clone, Debug, PartialEq)]
struct Got {
    gpu: u64,
    cpu: usize,
    size: (u32, u32, u32),
    format: u8,
    alpha_bits: u8,
    samples: u8,
    /// (address, w, h, format, out_shift), of `num_targets`.
    targets: Vec<(u64, u32, u32, u8, u8)>,
    cpus: [usize; GLES_MAX_TARGETS],
    pitches: [u32; GLES_MAX_TARGETS],
    tiled: u8,
    layers: [u32; GLES_MAX_TARGETS],
    id: (u32, u32),
    ids: [u32; GLES_MAX_TARGETS],
    gens: [u32; GLES_MAX_TARGETS],
    alpha_bits_rt: [u8; GLES_MAX_TARGETS],
    ds: (bool, u32),
    depth: (u32, u32),
    stencil: (u32, u32),
    ds_size: (u32, u32),
    depth_owned: (u64, u32),
}

impl Got {
    fn of(d: &GlesDraw) -> Got {
        Got {
            gpu: d.target_gpu,
            cpu: d.target_cpu as usize,
            size: (d.target_w, d.target_h, d.target_pitch),
            format: d.target_format,
            alpha_bits: d.target_alpha_bits,
            samples: d.samples,
            targets: d.targets[..d.num_targets as usize]
                .iter()
                .map(|t| (t.gpu, t.w, t.h, t.format, t.out_shift))
                .collect(),
            cpus: d.target_cpus.map(|p| p as usize),
            pitches: d.target_pitches,
            tiled: d.target_tiled,
            layers: d.target_layers,
            id: (d.target_id, d.target_gen),
            ids: d.target_ids,
            gens: d.target_gens,
            alpha_bits_rt: d.target_alpha_bits_rt,
            ds: (d.ds_persist, d.ds_id),
            depth: (d.depth_id, d.depth_gen),
            stencil: (d.stencil_id, d.stencil_gen),
            ds_size: (d.ds_w, d.ds_h),
            depth_owned: (d.depth_owned_gpu, d.depth_owned_pitch),
        }
    }
}

#[derive(Default)]
struct Fake {
    draws: Vec<Got>,
    kicks: u32,
}

static FAKE: Mutex<Fake> = Mutex::new(Fake { draws: Vec::new(), kicks: 0 });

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
    name: c"gl_target_record".as_ptr(),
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
    depth_resolve: None,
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
    cfg: EGLConfig,
    ctx: EGLContext,
    window: EGLSurface,
    /// A texture no framebuffer holds ([`App::forget`]).
    unrelated: GLuint,
    _serial: MutexGuard<'static, ()>,
}

/// The back end was handed `what`, not what `before` was handed.
fn differs(before: &Got, after: &Got, what: &str) {
    assert_ne!(before, after, "{what}: the change must show in the targets, or this proves nothing");
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

impl App {
    fn new() -> App {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        fake(|f| *f = Fake::default());
        #[rustfmt::skip]
        let want = [
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_SAMPLES, 0,
            EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
        ];
        // SAFETY: one test at a time (SERIAL); the tables are static; every
        // pointer passed is live for its call.
        let mut app = unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let dpy = eglGetDisplay(null_mut());
            assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
            let (mut cfg, mut n) = (null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
            App { dpy, cfg, ctx: null_mut(), window: null_mut(), unrelated: 0, _serial: serial }
        };
        app.ctx = app.context(null_mut());
        app.window = app.surface(W, H, W);
        app.current(app.window, app.ctx);
        scene();
        app.unrelated = texture();
        app
    }

    fn context(&self, share: EGLContext) -> EGLContext {
        let attribs = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        // SAFETY: as in `new`.
        let c = unsafe { eglCreateContext(self.dpy, self.cfg, share, attribs.as_ptr()) };
        assert!(!c.is_null());
        c
    }

    /// A window on memory of its own, rows `stride` pixels apart.
    fn surface(&self, w: u32, h: u32, stride: u32) -> EGLSurface {
        let mut win = GlesNativeWindow {
            phys: host_memory((stride * h * 4) as usize),
            width: w,
            height: h,
            stride_bytes: stride * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888,
        };
        // SAFETY: as in `new`; the description is read during the call.
        let s = unsafe { eglCreateWindowSurface(self.dpy, self.cfg, &mut win, null()) };
        assert!(!s.is_null());
        s
    }

    fn current(&self, s: EGLSurface, c: EGLContext) {
        // SAFETY: as in `new`.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, c) }, 1);
    }

    /// Every kept record goes stale: an image of a texture no framebuffer
    /// holds is specified.
    fn forget(&self) {
        let mut bound = 0;
        // SAFETY: plain GL calls; room for one value.
        unsafe {
            glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut bound);
            glBindTexture(GL_TEXTURE_2D, self.unrelated);
            image(GL_RGBA, GL_UNSIGNED_BYTE, 2, 2);
            glBindTexture(GL_TEXTURE_2D, bound as GLuint);
        }
        no_error("the unrelated image");
    }

    /// The targets of the framebuffer as it is: those of a draw now, which
    /// may use a kept record, of the one after it, which does unless the
    /// framebuffer is never kept, and of one that resolves them anew.
    fn targets(&self, what: &str) -> Got {
        let (kept, again) = (draw(), draw());
        self.forget();
        let fresh = draw();
        assert_eq!(kept, fresh, "{what}: the first draw after it");
        assert_eq!(again, fresh, "{what}: the second draw after it");
        /* the next change finds a record that was used */
        assert_eq!(draw(), fresh, "{what}");
        fresh
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: as in `new`. It destroys the surfaces and contexts left.
        unsafe { eglTerminate(self.dpy) };
    }
}

/// A program and a vertex buffer in the current context.
fn scene() {
    let shader = |kind: GLenum, text: &str| -> GLuint {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(kind);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), null());
            glCompileShader(s);
            s
        }
    };
    let (mut vbo, mut ok) = (0, 0);
    // SAFETY: plain GL calls; room for one name, 36 bytes of data.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, "attribute vec3 a;\nvoid main() { gl_Position = vec4(a, 1.0); }\n"));
        glAttachShader(
            p,
            shader(
                GL_FRAGMENT_SHADER,
                "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0, 0.5, 0.0, 1.0); }\n",
            ),
        );
        glBindAttribLocation(p, 0, c"a".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        glUseProgram(p);
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(GL_ARRAY_BUFFER, 36, [0f32; 9].as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE_B, 12, null());
        glEnableVertexAttribArray(0);
    }
    no_error("the scene");
}

/// A draw into the bound framebuffer: what the back end was handed.
fn draw() -> Got {
    let before = fake(|f| f.draws.len());
    // SAFETY: a plain GL call; the array reads the vertex buffer.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    no_error("the draw");
    fake(|f| {
        assert_eq!(f.draws.len(), before + 1, "one draw reached the back end");
        f.draws[before].clone()
    })
}

/// Every kick is submitted, and so done: an image call may keep the storage.
fn flush() {
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
}

/// A draw into the bound framebuffer is an error, and reaches no back end.
fn refused(what: &str) {
    let before = fake(|f| f.draws.len());
    // SAFETY: plain GL calls.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(glGetError(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}");
    }
    assert_eq!(fake(|f| f.draws.len()), before, "{what}: no draw reached the back end");
}

/* ---- objects -------------------------------------------------------------- */

/// The bound 2D texture's level 0, with no texels.
fn image(format: GLenum, type_: GLenum, w: u32, h: u32) {
    sized_image(format, format, type_, w, h);
}

fn sized_image(internal: GLenum, format: GLenum, type_: GLenum, w: u32, h: u32) {
    // SAFETY: a plain GL call with no pixels.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w as GLsizei, h as GLsizei, 0, format, type_, null()) };
}

/// A new texture, left bound, with no image.
fn texture() -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    t
}

fn rgba(w: u32, h: u32) -> GLuint {
    let t = texture();
    image(GL_RGBA, GL_UNSIGNED_BYTE, w, h);
    no_error("a texture");
    t
}

/// A new renderbuffer, left bound.
fn renderbuffer(format: GLenum, w: u32, h: u32) -> GLuint {
    let mut r = 0;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenRenderbuffers(1, &mut r);
        glBindRenderbuffer(GL_RENDERBUFFER, r);
    }
    storage(format, w, h);
    r
}

fn storage(format: GLenum, w: u32, h: u32) {
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, format, w as GLsizei, h as GLsizei) };
    no_error("renderbuffer storage");
}

fn bind(fb: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

fn attach_texture(point: GLenum, t: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0) };
    no_error("glFramebufferTexture2D");
}

fn attach_renderbuffer(point: GLenum, r: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, r) };
    no_error("glFramebufferRenderbuffer");
}

/// A new framebuffer object, left bound, with `t` at colour attachment 0.
fn framebuffer(t: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: a plain GL call; room for one name.
    unsafe { glGenFramebuffers(1, &mut fb) };
    bind(fb);
    attach_texture(GL_COLOR_ATTACHMENT0, t);
    fb
}

/// The address of texture `t`'s storage.
fn texture_gpu(t: GLuint) -> u64 {
    context::current().unwrap().texture_ref(t).unwrap().mem.gpu
}

fn renderbuffer_gpu(r: GLuint) -> u64 {
    context::current().unwrap().renderbuffer_ref(r).unwrap().mem.gpu
}

/* ---- the attachments ------------------------------------------------------ */

#[test]
fn attaching_and_detaching() {
    let app = App::new();
    let (a, b) = (rgba(16, 8), rgba(8, 8));
    framebuffer(a);
    let first = app.targets("texture a");
    assert_eq!((first.gpu, first.size.0, first.size.1), (texture_gpu(a), 16, 8));

    attach_texture(GL_COLOR_ATTACHMENT0, b);
    let got = app.targets("texture b in its place");
    assert_eq!((got.gpu, got.size.0, got.size.1), (texture_gpu(b), 8, 8));

    let r = renderbuffer(GL_RGBA8, 8, 8);
    attach_renderbuffer(GL_COLOR_ATTACHMENT0, r);
    let got = app.targets("a renderbuffer in its place");
    assert_eq!(got.gpu, renderbuffer_gpu(r));
    assert_ne!(got.id, (0, 0), "a renderbuffer has an identity");

    let without = got;
    assert_eq!((without.depth.0, without.ds.0), (0, false), "no depth yet");
    let z = renderbuffer(GL_DEPTH_COMPONENT16, 8, 8);
    attach_renderbuffer(GL_DEPTH_ATTACHMENT, z);
    let with = app.targets("a depth renderbuffer");
    assert_ne!(with.depth.0, 0);
    assert_eq!((with.ds.0, with.ds_size), (true, (8, 8)));
    attach_renderbuffer(GL_DEPTH_ATTACHMENT, 0);
    assert_eq!(app.targets("the depth detached"), without);

    attach_renderbuffer(GL_COLOR_ATTACHMENT0, 0);
    refused("nothing attached");
    attach_texture(GL_COLOR_ATTACHMENT0, a);
    assert_eq!(app.targets("texture a again"), first);
}

#[test]
fn attaching_another_face_or_layer_of_the_same_texture() {
    let app = App::new();
    let (mut cube, mut array) = (0, 0);
    // SAFETY: plain GL calls; room for one name each; no pixels.
    unsafe {
        glGenTextures(1, &mut cube);
        glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        for face in 0..6 {
            let t = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
            glTexImage2D(t, 0, GL_RGBA as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, null());
        }
        glGenTextures(1, &mut array);
        glBindTexture(GL_TEXTURE_2D_ARRAY, array);
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, 8, 8, 3);
    }
    no_error("the textures");
    framebuffer(rgba(8, 8));
    let mut before = app.targets("a 2D texture");
    for face in [0, 3, 5] {
        let t = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
        // SAFETY: a plain GL call.
        unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, cube, 0) };
        let got = app.targets("a cube face");
        differs(&before, &got, "a cube face");
        before = got;
    }
    for layer in 0..3 {
        // SAFETY: a plain GL call.
        unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, array, 0, layer) };
        let got = app.targets("an array layer");
        differs(&before, &got, "an array layer");
        before = got;
    }
}

/// glDrawBuffers: how many targets a draw has, and which one is its own.
#[test]
fn draw_buffers() {
    let app = App::new();
    let (a, b) = (rgba(8, 8), rgba(8, 8));
    framebuffer(a);
    attach_texture(GL_COLOR_ATTACHMENT1, b);
    let addresses = |g: &Got| g.targets.iter().map(|t| t.0).collect::<Vec<_>>();
    let one = app.targets("the default draw buffer");
    assert_eq!(addresses(&one), [texture_gpu(a)]);

    let buffers = |list: &[GLenum]| {
        // SAFETY: `list` is live for the call.
        unsafe { glDrawBuffers(list.len() as GLsizei, list.as_ptr()) };
        no_error("glDrawBuffers");
    };
    buffers(&[GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1]);
    assert_eq!(addresses(&app.targets("both draw buffers")), [texture_gpu(a), texture_gpu(b)]);
    buffers(&[GL_NONE, GL_COLOR_ATTACHMENT1]);
    let second = app.targets("the second alone");
    assert_eq!((addresses(&second), second.targets[0].4), (vec![texture_gpu(b)], 1));
    buffers(&[GL_COLOR_ATTACHMENT0]);
    assert_eq!(app.targets("the first alone"), one);
}

/* ---- the images behind them ----------------------------------------------- */

#[test]
fn a_texture_s_storage_specified_again() {
    let app = App::new();
    let t = rgba(16, 8);
    framebuffer(t);
    let first = app.targets("16x8");

    image(GL_RGBA, GL_UNSIGNED_BYTE, 32, 32);
    let got = app.targets("glTexImage2D of another size");
    assert_eq!((got.gpu, got.size.0, got.size.1), (texture_gpu(t), 32, 32));
    differs(&first, &got, "another size");

    image(GL_RGB, GL_UNSIGNED_BYTE, 32, 32);
    let rgb = app.targets("glTexImage2D of another format");
    assert_eq!((got.alpha_bits, rgb.alpha_bits), (8, 0));

    /* an image call that keeps the storage */
    let before = app.targets("before");
    flush();
    image(GL_RGB, GL_UNSIGNED_BYTE, 32, 32);
    assert_eq!(app.targets("the same image again"), before);

    // SAFETY: a plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 16) };
    let got = app.targets("glTexStorage2D");
    assert_eq!((got.gpu, got.size.0, got.size.1), (texture_gpu(t), 8, 16));
}

/// An image call that keeps the storage and changes only the format the
/// attachment is judged by: an unsized depth format is not depth-renderable
/// (ES 3.0 4.4.4.2), a sized one is.
#[test]
fn a_format_changed_over_kept_storage() {
    let app = App::new();
    framebuffer(rgba(8, 8));
    let z = texture();
    sized_image(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 8, 8);
    attach_texture(GL_DEPTH_ATTACHMENT, z);
    let sized = app.targets("a sized depth texture");
    let gen = || context::current().unwrap().texture_ref(z).unwrap().storage_gen;
    let kept = gen();
    flush();
    sized_image(GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 8, 8);
    assert_eq!(gen(), kept, "the storage is kept, or this proves nothing");
    refused("an unsized depth texture");
    sized_image(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 8, 8);
    assert_eq!(app.targets("a sized depth texture again"), sized);
}

/// The core lays a chain out for a small image that sits in the kept storage
/// of a large one: glGenerateMipmap makes the chain's own storage
/// (`relayout_keeping_levels`, src/gl/texture.rs, allocates the new storage
/// while the old one is still there), and the next draw has it, wider rows
/// and all.
#[test]
fn a_chain_laid_out_in_kept_storage() {
    let app = App::new();
    let t = rgba(64, 64);
    let large = texture_gpu(t);
    image(GL_RGBA, GL_UNSIGNED_BYTE, 12, 20);
    assert_eq!(texture_gpu(t), large, "the storage is kept, or this proves nothing");
    framebuffer(t);
    let one = app.targets("one level");
    assert_eq!((one.gpu, one.size.0, one.size.1), (large, 12, 20));
    flush();
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    no_error("glGenerateMipmap");
    assert_ne!(texture_gpu(t), large, "the chain has storage of its own, or this proves nothing");
    let got = app.targets("the whole chain");
    assert_eq!(got.gpu, texture_gpu(t));
    if cfg!(feature = "gpu-powervr") {
        assert_eq!(got.size.2, 16, "the chain's rows are the power-of-two width");
    }
}

/// The core lays a texture's chain out again on its own: glGenerateMipmap of
/// an image that has one level (where the back end holds such a chain).
#[test]
fn storage_replaced_by_glgeneratemipmap() {
    let app = App::new();
    let t = rgba(12, 20);
    framebuffer(t);
    app.targets("one level");
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    no_error("glGenerateMipmap");
    assert_eq!(app.targets("the whole chain").gpu, texture_gpu(t));
}

#[test]
fn a_renderbuffer_s_storage_specified_again() {
    let app = App::new();
    framebuffer(rgba(8, 8));
    let r = renderbuffer(GL_RGBA8, 8, 8);
    attach_renderbuffer(GL_COLOR_ATTACHMENT0, r);
    let first = app.targets("8x8");
    storage(GL_RGBA8, 8, 8);
    let again = app.targets("the same storage again");
    assert_eq!((again.gpu, again.id.0), (renderbuffer_gpu(r), first.id.0));
    assert_ne!(again.id.1, first.id.1, "another generation");
    storage(GL_RGB565, 16, 4);
    let got = app.targets("another size and format");
    assert_eq!((got.size.0, got.size.1, got.alpha_bits), (16, 4, 0));

    let z = renderbuffer(GL_DEPTH_COMPONENT16, 16, 4);
    attach_renderbuffer(GL_DEPTH_ATTACHMENT, z);
    let first = app.targets("a depth renderbuffer");
    storage(GL_DEPTH_COMPONENT16, 32, 8);
    let got = app.targets("its storage again");
    assert_eq!(got.ds_size, (32, 8));
    assert_eq!(got.depth.0, first.depth.0);
    assert_ne!(got.depth.1, first.depth.1, "another generation");
}

/// An EGLImage becomes the storage of an attached texture.
#[test]
fn an_eglimage_becomes_the_storage() {
    let app = App::new();
    let mut native = GlesNativeWindow {
        phys: host_memory(16 * 16 * 4),
        width: 16,
        height: 16,
        stride_bytes: 16 * 4,
        format: GLES_NATIVE_FORMAT_XRGB8888,
    };
    // SAFETY: a native buffer's description, read during the call.
    let img = unsafe {
        eglCreateImageKHR(app.dpy, null_mut(), EGL_NATIVE_PIXMAP_KHR as EGLenum, (&raw mut native).cast(), null())
    };
    assert!(!img.is_null(), "0x{:x}", unsafe { eglGetError() });
    let t = rgba(8, 8);
    framebuffer(t);
    let own = app.targets("its own storage");
    // SAFETY: a live image.
    unsafe { glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img) };
    no_error("glEGLImageTargetTexture2DOES");
    let got = app.targets("the image's storage");
    assert_eq!((got.gpu, got.size.0, got.size.1), (native.phys, 16, 16));
    differs(&own, &got, "the image's storage");
}

/// An attached renderbuffer or texture becomes the source of an EGLImage: the
/// storage stays and is the image's from then on. A renderbuffer's identity,
/// by which the back end keeps what is its alone, goes (`fb_target_identity`).
#[test]
fn an_eglimage_made_of_an_attachment() {
    let app = App::new();
    let make = |target: EGLenum, name: GLuint| {
        // SAFETY: the current context's object; no attribute list.
        unsafe { eglCreateImageKHR(app.dpy, eglGetCurrentContext(), target, name as usize as EGLClientBuffer, null()) }
    };
    framebuffer(rgba(8, 8));
    let r = renderbuffer(GL_RGBA8, 8, 8);
    attach_renderbuffer(GL_COLOR_ATTACHMENT0, r);
    let own = app.targets("its own storage");
    assert_ne!((own.id, own.ids[0], own.gens[0]), ((0, 0), 0, 0), "a renderbuffer has an identity");
    let img = make(EGL_GL_RENDERBUFFER as EGLenum, r);
    let got = app.targets("the renderbuffer is an image's");
    assert!(!img.is_null());
    let none = [0; GLES_MAX_TARGETS];
    assert_eq!(got, Got { id: (0, 0), ids: none, gens: none, ..own }, "the same storage, no identity");

    let t = rgba(8, 8);
    attach_texture(GL_COLOR_ATTACHMENT0, t);
    let own = app.targets("a texture");
    assert!(!make(EGL_GL_TEXTURE_2D as EGLenum, t).is_null());
    assert_eq!(app.targets("the texture is an image's"), own);
}

/* ---- objects that go ------------------------------------------------------ */

#[test]
fn deleting_an_attached_object() {
    let app = App::new();
    let (t, r) = (rgba(8, 8), renderbuffer(GL_RGBA8, 8, 8));
    let z = renderbuffer(GL_DEPTH_COMPONENT16, 8, 8);
    framebuffer(t);
    attach_renderbuffer(GL_DEPTH_ATTACHMENT, z);
    assert_ne!(app.targets("with depth").depth.0, 0);
    // SAFETY: one name each.
    unsafe { glDeleteRenderbuffers(1, &z) };
    assert_eq!(app.targets("the depth deleted").depth.0, 0);
    // SAFETY: as above.
    unsafe { glDeleteTextures(1, &t) };
    refused("the colour texture deleted");
    attach_renderbuffer(GL_COLOR_ATTACHMENT0, r);
    app.targets("a renderbuffer");
    // SAFETY: as above.
    unsafe { glDeleteRenderbuffers(1, &r) };
    refused("the renderbuffer deleted");
}

/// Deleted while its framebuffer is not bound, a texture stays that
/// framebuffer's image, also when its name comes to mean a new texture and
/// the old one moves to another slot: that slot carries the draws' kicks.
#[test]
fn an_orphan_moved_to_another_slot() {
    let app = App::new();
    let t = rgba(8, 8);
    let fb = framebuffer(t);
    let first = app.targets("the texture");
    bind(0);
    // SAFETY: one name; a deleted name bound again makes a new object.
    unsafe {
        glDeleteTextures(1, &t);
        glBindTexture(GL_TEXTURE_2D, t);
    }
    bind(fb);
    flush();
    assert_eq!(draw(), first);
    let c = context::current().unwrap();
    let slot = c.framebuffer_ref(fb).unwrap().color.name;
    assert_ne!(slot, t, "the orphan moved, or this proves nothing");
    let kick = fake(|f| f.kicks + 1);
    assert_eq!(texture_target_use(c, slot as usize), kick, "the orphan's slot is stamped");
    assert_ne!(texture_target_use(c, t as usize), kick, "the new texture is not");
    image(GL_RGBA, GL_UNSIGNED_BYTE, 32, 32);
    assert_ne!(texture_gpu(t), first.gpu);
    assert_eq!(app.targets("the orphan"), first);
}

#[test]
fn a_framebuffer_deleted_and_its_name_used_again() {
    let app = App::new();
    let (a, b) = (rgba(8, 8), rgba(16, 16));
    let fb = framebuffer(a);
    assert_eq!(app.targets("the first object").gpu, texture_gpu(a));
    // SAFETY: one name.
    unsafe { glDeleteFramebuffers(1, &fb) };
    assert_eq!(draw().gpu, context::current().unwrap().default_surface.gpu, "the window, bound by the delete");
    bind(fb);
    refused("a new object under the name");
    attach_texture(GL_COLOR_ATTACHMENT0, b);
    assert_eq!(app.targets("the new object").gpu, texture_gpu(b));
}

/* ---- what is bound -------------------------------------------------------- */

/// More framebuffers than records are kept, each drawn into in turn: a draw
/// has the targets of the one bound.
#[test]
fn binding_another_framebuffer() {
    let app = App::new();
    let window = app.targets("the window");
    let made: Vec<(GLuint, u64)> = (0..9)
        .map(|_| {
            let t = rgba(8, 8);
            (framebuffer(t), texture_gpu(t))
        })
        .collect();
    for _ in 0..3 {
        for &(fb, gpu) in &made {
            bind(fb);
            assert_eq!((draw().gpu, draw().gpu), (gpu, gpu));
            bind(0);
            assert_eq!(draw(), window);
        }
    }
    /* the first and the fifth have one slot: back and forth */
    for k in [0, 4, 0, 4, 8, 0] {
        bind(made[k].0);
        assert_eq!(draw().gpu, made[k].1);
    }
}

/// Two contexts, each with a framebuffer object of the same name.
#[test]
fn eglmakecurrent_of_another_context() {
    let app = App::new();
    let other = app.context(null_mut());
    let second = app.surface(W, H, W);
    let t = rgba(8, 8);
    let fb = framebuffer(t);
    let first = app.targets("the first context");
    app.current(second, other);
    scene();
    let window = draw();
    assert_eq!(window.gpu, context::current().unwrap().default_surface.gpu);
    let u = rgba(16, 16);
    assert_eq!(framebuffer(u), fb, "the names are the same, or this proves nothing");
    let got = draw();
    assert_eq!((got.gpu, got.size.0), (texture_gpu(u), 16));
    app.current(app.window, app.ctx);
    assert_eq!(draw(), first);
    app.current(second, other);
    assert_eq!(draw(), got);
}

/* ---- the window ----------------------------------------------------------- */

/// eglSwapBuffers: the next frame's draws go into the next back buffer.
#[test]
fn the_next_back_buffer_after_a_swap() {
    let app = App::new();
    let mut seen = Vec::new();
    for frame in 0..6 {
        let got = app.targets("a frame");
        assert_eq!(got.gpu, context::current().unwrap().default_surface.gpu, "frame {frame}");
        assert!(seen.last() != Some(&got.gpu), "frame {frame}: another buffer than the frame before");
        seen.push(got.gpu);
        // SAFETY: a live window, current.
        assert_eq!(unsafe { eglSwapBuffers(app.dpy, app.window) }, 1);
    }
}

/// eglMakeCurrent of another window, of another size (a resize is a new
/// window surface here), and of one that is a view into wider rows.
#[test]
fn eglmakecurrent_of_another_window_and_a_resize() {
    let app = App::new();
    let first = app.targets("the first window");
    assert_eq!((first.size.0, first.size.1), (W, H));
    let large = app.surface(W * 2, H * 2, W * 2);
    app.current(large, app.ctx);
    let got = app.targets("a larger window");
    assert_eq!((got.size.0, got.size.1, got.ds_size), (W * 2, H * 2, (W * 2, H * 2)));
    differs(&first, &got, "a larger window");
    let view = app.surface(W, H, W * 4);
    app.current(view, app.ctx);
    assert_eq!(app.targets("a view into wider rows").size, (W, H, W * 4));
    app.current(app.window, app.ctx);
    assert_eq!(app.targets("the first window again"), first);
}

/// The window's depth and stencil, where the back end owns their layout, is
/// the storage the surface holds.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_window_s_owned_depth_goes_with_it() {
    let app = App::new();
    let first = app.targets("the first window");
    assert_ne!(first.depth_owned.0, 0, "the surface holds its depth, or this proves nothing");
    let other = app.surface(W, H, W);
    app.current(other, app.ctx);
    let got = app.targets("the other window");
    assert_ne!(got.depth_owned.0, 0);
    assert_ne!(got.depth_owned.0, first.depth_owned.0);
}

/* ---- the C API: one change to a call -------------------------------------- */

fn memory(w: u32, h: u32) -> OsalGpuMem {
    let size = (w * h * 4) as usize;
    let p = host_memory(size);
    OsalGpuMem { cpu: p as *mut c_void, gpu: p, phys: p, size, impl_: p as *mut c_void }
}

/// eglMakeCurrent and eglSwapBuffers bind a surface and set its pitch; each
/// alone is a change too.
#[test]
fn a_surface_bound_and_a_pitch_set() {
    let _app = App::new();
    let first = (draw(), draw()).1;
    let mut m = memory(W * 2, H);
    // SAFETY: a live descriptor of W * 2 x H pixels.
    assert_eq!(unsafe { context::gl_context_bind_surface(&mut m, W, H, first.format, 1) }, 0);
    let bound = (draw(), draw()).1;
    let want = Got { ds: bound.ds, depth: bound.depth, stencil: bound.stencil, ..at(&first, m.gpu) };
    assert_eq!(bound, Got { depth_owned: bound.depth_owned, ..want });
    /* the context's own storage where the back end owns its layout, none of
     * the EGL surface's */
    assert_eq!(bound.depth_owned.0 != 0, cfg!(feature = "gpu-vivante"));
    assert!(bound.depth_owned.0 == 0 || bound.depth_owned.0 != first.depth_owned.0);
    assert_eq!(context::set_default_pitch(W * 2), 0);
    assert_eq!(draw().size, (W, H, W * 2));
    assert_eq!(context::set_default_pitch(0), 0);
    assert_eq!(draw(), bound);
}

/// `g` with its one target at `gpu`.
fn at(g: &Got, gpu: u64) -> Got {
    let mut g = Got { gpu, cpu: gpu as usize, ..g.clone() };
    (g.targets[0].0, g.cpus[0]) = (gpu, gpu as usize);
    g
}

/// Two contexts made current in turn with nothing else changed, and a
/// context in the pool slot of one that was destroyed.
#[test]
fn contexts_made_current_and_a_slot_used_again() {
    let app = App::new();
    app.current(null_mut(), null_mut());
    // SAFETY: as in `App::new`.
    assert_eq!(unsafe { eglDestroyContext(app.dpy, app.ctx) }, 1);
    let (mut m1, mut m2) = (memory(8, 8), memory(16, 16));
    // SAFETY: live descriptors; the contexts made here, each destroyed once.
    unsafe {
        let a = context::gl_context_create(4, 4);
        scene();
        let group = (*a).group;
        let b = context::gl_context_create_for_surface(&mut m1, 8, 8, backend::GLES_SURF_RGBA8888, 1, group);
        assert!(!b.is_null());
        scene();
        let index = (*b).index;
        for _ in 0..2 {
            context::gl_context_set_current(a);
            assert_eq!(draw().gpu, (*a).default_surface.gpu);
            context::gl_context_set_current(b);
            assert_eq!(draw().gpu, m1.gpu);
        }
        context::gl_context_destroy(b);
        let b = context::gl_context_create_for_surface(&mut m2, 16, 16, backend::GLES_SURF_RGBA8888, 1, group);
        assert_eq!((*b).index, index, "the slot is used again, or this proves nothing");
        scene();
        assert_eq!(draw().gpu, m2.gpu);
        context::gl_context_destroy(b);
        context::gl_context_destroy(a);
    }
}

/* ---- what every draw does --------------------------------------------------- */

/// A draw that uses the kept targets stamps what it renders into with its own
/// kick, every colour target and the depth texture.
#[test]
fn each_draw_stamps_its_targets() {
    let app = App::new();
    let (a, b) = (rgba(8, 8), rgba(8, 8));
    let z = texture();
    sized_image(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 8, 8);
    framebuffer(a);
    attach_texture(GL_COLOR_ATTACHMENT1, b);
    attach_texture(GL_DEPTH_ATTACHMENT, z);
    let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: two values.
    unsafe { glDrawBuffers(2, both.as_ptr()) };
    app.targets("two colour targets and depth");
    for _ in 0..3 {
        draw();
        let kick = fake(|f| f.kicks + 1);
        let c = context::current().unwrap();
        for t in [a, b, z] {
            assert_eq!(texture_target_use(c, t as usize), kick, "texture {t}");
        }
        flush();
        assert_eq!(fake(|f| f.kicks + 1), kick + 1, "the next draw is in another kick");
    }
}
