// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: a draw or a clear into a linear EGLImage beside depth, and
//! `gl_context_create`, get their memory when it fits only once freed memory
//! is returned (issue #24).
//!
//! Such an image is drawn in a tiled render resource that the first draw
//! allocates (`egl::image_render_resource`, tests/gc_external_colour_depth.rs)
//! while the draw is being built. A GPU block freed while a kick may still use
//! it is held until that kick completes (src/osal/gc_frees.h), so the request
//! can be refused although its memory is about to come back: the frame is
//! submitted and waited for, once, and the request made again. From the
//! streams submitted:
//!
//! - the draw after such a wait has the target, texture, uniforms, vertices
//!   and indices it has when the memory is there at once, and every draw,
//!   clear and copy is in the streams once;
//! - memory that never fits is GL_OUT_OF_MEMORY after one wait at most, and
//!   another image's render resource keeps its address and its bytes;
//! - memory that fits makes no submit and no wait.
//!
//! The stand-in OSAL is the one of `tests/gc_surface_alloc_waits.rs`, and it
//! keeps what the streams say: a pool of a settable size that holds freed
//! blocks for the frame being recorded, else for the last kick submitted. A
//! kick completes only when it is waited for. No GPU runs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_image_render_waits
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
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
use yakogl::vivante::kick::GcKick;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------ */

#[derive(Default)]
struct Platform {
    /// Live blocks (held ones too) by GPU address.
    allocs: BTreeMap<u64, (Box<[u64]>, usize)>,
    next: u64,
    /// Bytes the pool gives out at once.
    limit: u64,
    live: u64,
    /// Freed blocks and the fence each waits for.
    held: Vec<(u64, i64)>,
    frame_open: bool,
    submitted: i64,
    completed: i64,
    waits: u64,
    /// The next wait says that the GPU was reset under the kick.
    lose_next: bool,
    /// The GPU address each physical address was mapped at, and the mapping.
    mapped: BTreeMap<u64, u64>,
    /// The constants, registers and events of the streams submitted.
    reg: BTreeMap<u32, u32>,
    events: Vec<Ev>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

impl Platform {
    fn release(&mut self, gpu: u64) {
        if let Some((mem, size)) = self.allocs.remove(&gpu) {
            self.live -= size as u64;
            /* leaked: addresses are not reused, so a stale one is seen */
            core::mem::forget(mem);
        }
    }

    /// `N` 32-bit words at GPU address `gpu`, inside one live block.
    fn words<const N: usize>(&self, gpu: u32) -> Option<[u32; N]> {
        let (&base, (mem, size)) = self.allocs.range(..=u64::from(gpu)).next_back()?;
        let off = (u64::from(gpu) - base) as usize;
        if off + 4 * N > *size {
            return None;
        }
        // SAFETY: inside the block (checked just above).
        Some(unsafe { ((mem.as_ptr() as *const u8).add(off) as *const [u32; N]).read_unaligned() })
    }

    fn drain(&mut self) {
        let completed = self.completed;
        let (done, held) = std::mem::take(&mut self.held).into_iter().partition(|&(_, f)| f <= completed);
        self.held = held;
        for (gpu, _) in Vec::<(u64, i64)>::into_iter(done) {
            self.release(gpu);
        }
    }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.drain();
        if size == 0 || p.live + size as u64 > p.limit {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        p.next += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.next;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, (mem, size));
        p.live += size as u64;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() {
            let fence = if p.frame_open { p.submitted + 1 } else { p.submitted };
            p.held.push((m.gpu, fence));
            p.drain();
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let stream = {
            let (mem, size) = &p.allocs[&k.stream_gpu];
            assert!(k.stream_bytes as usize <= *size);
            // SAFETY: the stream's own bytes.
            unsafe { core::slice::from_raw_parts(mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec()
        };
        p.read(&stream);
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
        if core::mem::take(&mut p.lose_next) {
            return -125;
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: a u32 in-parameter of the size checked.
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.frame_open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

/// A window's pages at an address of their own: no pool memory, and never
/// freed by the library.
unsafe extern "C" fn p_map_phys(heap_base: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.next += (size as u64).div_ceil(4096) * 4096;
        let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu: heap_base + p.next, phys, size, impl_: cpu } };
        p.mapped.insert(phys, heap_base + p.next);
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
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

/* ---- what the streams say --------------------------------------------- */

/// What the GPU is told to do, with the state it does it in.
#[derive(Clone, Debug, PartialEq)]
enum Ev {
    Draw {
        /// PE_PIPE_COLOR_ADDR(0).
        target: u32,
        /// Level 0 of the fragment sampler's texture descriptor.
        texture: u32,
        /// Which of [`TINTS`] the constants hold.
        tints: Vec<usize>,
        /// The first two vertices.
        vertices: [u32; 8],
        /// The six indices of an indexed draw, two a word.
        indices: Option<[u32; 3]>,
    },
    /// A copy of the resolve engine.
    Copy { src: u32, dst: u32 },
    /// A fill of the resolve engine.
    Fill { dst: u32 },
}

/// The uniform colours of the draws; no value is twice in them.
const TINTS: [[f32; 4]; 2] =
    [[0.1015625, 0.2109375, 0.3203125, 0.4296875], [0.5390625, 0.6484375, 0.7578125, 0.8671875]];

impl Platform {
    fn read(&mut self, words: &[u32]) {
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            i += match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    for (k, v) in words[i + 1..].iter().take(count).enumerate() {
                        let r = (w & 0xffff) * 4 + 4 * k as u32;
                        self.reg.insert(r, *v);
                        if r == GC_RS_KICKER {
                            let dst = self.at(rs_pipe_dest_addr(0));
                            self.events.push(match self.at(GC_RS_CLEAR_CONTROL) {
                                0 => Ev::Copy { src: self.at(rs_pipe_source_addr(0)), dst },
                                _ => Ev::Fill { dst },
                            });
                        }
                    }
                    1 + count
                }
                GC_OP_DRAW_INSTANCED => {
                    let indexed = w & 0x0010_0000 != 0;
                    let draw = self.draw(indexed);
                    self.events.push(draw);
                    4
                }
                GC_OP_STALL => 2,
                _ => 1,
            };
            /* commands start on a 64-bit boundary */
            i = i.next_multiple_of(2);
        }
    }

    fn at(&self, r: u32) -> u32 {
        self.reg.get(&r).copied().unwrap_or(0)
    }

    fn draw(&self, indexed: bool) -> Ev {
        let file = GC_SH_HALTI5_UNIFORMS_VS..GC_SH_HALTI5_UNIFORMS_PS + GC_NUM_CONSTANTS * 16;
        let tint = |t: &[f32; 4]| {
            self.reg.range(file.clone()).any(|(&r, _)| (0..4).all(|k| self.at(r + 4 * k) == t[k as usize].to_bits()))
        };
        let desc: Option<[u32; GC_TEXDESC_BYTES / 4]> = self.words(self.at(nte_descriptor_addr(0)));
        Ev::Draw {
            target: self.at(pe_pipe_color_addr(0)),
            texture: desc.map_or(0, |d| d[texdesc_lod_addr(0) as usize / 4]),
            tints: (0..TINTS.len()).filter(|&i| tint(&TINTS[i])).collect(),
            vertices: self.words(self.at(nfe_vertex_streams_base_addr(0))).expect("the vertices"),
            indices: indexed.then(|| self.words(self.at(GC_FE_INDEX_STREAM_BASE_ADDR)).expect("the indices")),
        }
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FS: &str =
    "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nuniform vec4 tint;\nout vec4 o;\n\
                  void main() { o = texture(s, vec2(0.3, 0.6)) + tint; }\n";

fn link() -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// The vertices of draw `n`: the same quad at a depth of its own.
const fn quad(z: f32) -> [f32; 16] {
    [-1.0, -1.0, z, 1.0, -1.0, 1.0, z, 1.0, 1.0, -1.0, z, 1.0, 1.0, 1.0, z, 1.0]
}
static QUADS: [[f32; 16]; 2] = [quad(0.25), quad(0.5)];
static INDICES: [u16; 6] = [0, 1, 2, 2, 1, 3];

/// Side of the window, and of the small textures.
const SIDE: u32 = 64;
/// The images, and the bytes of one's rows and of its render resource.
const W: u32 = 256;
const H: u32 = 128;
const ROWS: u64 = (W * H * 4) as u64;
const WINDOW_PHYS: u64 = 0x8000_0000;

/// What a case draws with.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
    window: EGLSurface,
    prog: GLuint,
    /// A texture for each of the two draws.
    tex: [GLuint; 2],
}

/// Bring the back end up on the stand-in OSAL and run `case` with a window
/// current, after the frames that have made what a program and a frame keep.
fn on_gc7000(case: impl FnOnce(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, (mem, _)) in core::mem::take(&mut p.allocs) {
            core::mem::forget(mem);
        }
        let next = p.next;
        *p = Platform { next, limit: 1 << 30, ..Platform::default() };
    });
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists; a window's description, read
    // during the call.
    let rig = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let want = [EGL_RED_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_SAMPLES, 0, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, EGLint) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let mut win = native(WINDOW_PHYS, SIDE, SIDE);
        let window = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!window.is_null(), "a window: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, window, window, ctx), 1);
        let prog = link();
        let tex = [texture(SIDE), texture(SIDE)];
        glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
        glEnable(GL_DEPTH_TEST);
        Rig { dpy, ctx, window, prog, tex }
    };
    /* both kinds of draw, in every stream slot */
    for _ in 0..4 {
        rig.draw(0, false);
        rig.draw(1, true);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
    // SAFETY: a live display.
    unsafe { eglTerminate(rig.dpy) };
    yakogl::vivante::backend::gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// An application's buffer of RGBA8888 rows at `phys`.
fn native(phys: u64, width: u32, height: u32) -> GlesNativeWindow {
    GlesNativeWindow { phys, width, height, stride_bytes: width * 4, format: GLES_NATIVE_FORMAT_RGBA8888 }
}

/// A `size` square RGBA8 texture, bound.
fn texture(size: u32) -> GLuint {
    let mut t: GLuint = 0;
    let (f, n) = (GL_RGBA8 as GLint, size as GLsizei);
    // SAFETY: plain GL calls; no data.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, f, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    no_error("glTexImage2D");
    t
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

fn bind(fb: GLuint) {
    // SAFETY: a live framebuffer, or the window.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

fn clear() {
    // SAFETY: a plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT) };
}

impl Rig {
    /// Draw `n` (its quad, texture and tint) into the bound framebuffer.
    fn draw(&self, n: usize, indexed: bool) {
        // SAFETY: plain GL calls; the vertices and indices are statics.
        unsafe {
            glUseProgram(self.prog);
            glBindTexture(GL_TEXTURE_2D, self.tex[n]);
            glUniform4fv(glGetUniformLocation(self.prog, c"tint".as_ptr()), 1, TINTS[n].as_ptr());
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUADS[n].as_ptr() as *const c_void);
            if indexed {
                glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, INDICES.as_ptr() as *const c_void);
            } else {
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            }
        }
    }

    /// Leave a draw into the window, and memory for `bytes` held by it: in
    /// the open frame, or in the kick still running. The pool has `free`
    /// bytes besides.
    fn hold(&self, side: u32, free: u64, open_frame: bool) {
        let t = texture(side);
        bind(0);
        self.draw(0, false);
        no_error("the window's draw");
        assert!(with_platform(|p| p.frame_open), "the draw is not submitted yet");
        if !open_frame {
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
        }
        let before = live();
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &t) };
        assert_eq!(live(), before, "the texture's memory is held");
        with_platform(|p| p.limit = p.live + free);
    }

    /// The events since `from`, with the addresses named.
    fn events(&self, from: usize, image: &Image) -> Vec<String> {
        with_platform(|p| {
            let window = p.mapped[&WINDOW_PHYS];
            let name = |a: u32| match u64::from(a) {
                a if a == window => "the window".into(),
                a if a == image.rows => "the rows".into(),
                a => match p.allocs.range(..=a).next_back() {
                    Some((&base, (_, size))) if a == base && *size as u64 == ROWS => "the resource".to_string(),
                    _ => format!("0x{a:x}"),
                },
            };
            let texel = |a: u32| {
                let of = |t: GLuint| context::current().and_then(|c| c.texture_ref(t)).map(|t| t.mem.gpu);
                self.tex.iter().position(|&t| of(t) == Some(u64::from(a)))
            };
            p.events[from..]
                .iter()
                .map(|e| match e {
                    Ev::Draw { target, texture, tints, vertices, indices } => format!(
                        "draw into {}: texture {:?}, tints {tints:?}, {vertices:x?}, {indices:x?}",
                        name(*target),
                        texel(*texture)
                    ),
                    Ev::Copy { src, dst } => format!("copy {} to {}", name(*src), name(*dst)),
                    Ev::Fill { dst } => format!("fill {}", name(*dst)),
                })
                .collect()
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture,
    Renderbuffer,
}

/// A complete framebuffer of a linear EGLImage and a depth renderbuffer.
struct Image {
    fb: GLuint,
    /// The GPU address of the image's rows.
    rows: u64,
}

fn image(phys: u64, kind: Kind) -> Image {
    let (mut fb, mut name) = (0, 0);
    let mut buffer = native(phys, W, H);
    // SAFETY: a live display; the buffer's description is read during the
    // call; plain GL calls.
    unsafe {
        let (dpy, target) = (eglGetCurrentDisplay(), EGL_NATIVE_PIXMAP_KHR as EGLenum);
        let img = eglCreateImageKHR(dpy, core::ptr::null_mut(), target, (&raw mut buffer).cast(), core::ptr::null());
        assert!(!img.is_null(), "eglCreateImageKHR: 0x{:x}", eglGetError());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            Kind::Texture => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
            }
            Kind::Renderbuffer => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, name);
            }
        }
        /* rendered into its rows before it has depth: a texture's first
         * render converts the rows, and waits for every kick to do it
         * (`texture::take_pe_order`), which is not this file's wait */
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        glGenRenderbuffers(1, &mut name);
        glBindRenderbuffer(GL_RENDERBUFFER, name);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W as GLsizei, H as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, name);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{kind:?}");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    no_error("the image's framebuffer");
    Image { fb, rows: with_platform(|p| p.mapped[&phys]) }
}

fn live() -> u64 {
    with_platform(|p| p.live)
}

fn event_count() -> usize {
    with_platform(|p| p.events.len())
}

/// The back end's waits for everything submitted (`finish`) and the submits
/// so far.
fn work() -> (u32, i64) {
    (yakogl::vivante::backend::gc_finishes(), with_platform(|p| p.submitted))
}

/// The OSAL's waits for a kick so far.
fn kick_waits() -> u64 {
    with_platform(|p| p.waits)
}

/// Side of a texture whose memory holds a render resource twice.
const HELD: u32 = 256;

/* ---- the cases: a linear EGLImage --------------------------------------- */

/// What is done to the image while the window's draw holds the memory.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Arrays,
    Elements,
    /// A whole clear and the draw it is fused into.
    ClearedArrays,
    /// A clear drawn on its own, before the draw.
    ScissoredElements,
    /// A clear that no draw follows.
    Clear,
}

/// Use the image with the pool at `free` bytes and a held texture; the
/// events of the whole of it, and the finishes and submits up to the end of
/// the last GL call on the image.
fn scene(kind: Kind, what: Use, open_frame: bool, free: u64) -> (Vec<String>, (u32, i64)) {
    let mut out = None;
    on_gc7000(|rig| {
        let img = image(0x9000_0000, kind);
        finish();
        let from = event_count();
        rig.hold(HELD, free, open_frame);
        let w = work();
        bind(img.fb);
        if what == Use::ScissoredElements {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, 8, 8);
            }
        }
        if !matches!(what, Use::Arrays | Use::Elements) {
            clear();
        }
        // SAFETY: a plain GL call.
        unsafe { glDisable(GL_SCISSOR_TEST) };
        match what {
            Use::Arrays | Use::ClearedArrays => rig.draw(1, false),
            Use::Elements | Use::ScissoredElements => rig.draw(1, true),
            // SAFETY: a plain GL call.
            Use::Clear => unsafe { glFlush() },
        }
        no_error(&format!("{kind:?}, {what:?}, open frame {open_frame}"));
        let now = work();
        finish();
        no_error("glFinish");
        out = Some((rig.events(from, &img), (now.0 - w.0, now.1 - w.1)));
    });
    out.expect("the case ran")
}

/// The render resource fits only once the window's frame is done: one wait,
/// and the streams do what they do when it fits at once.
#[test]
fn a_draw_into_a_linear_image_waits_for_its_render_resource() {
    for kind in [Kind::Texture, Kind::Renderbuffer] {
        for what in [Use::Arrays, Use::Elements, Use::ClearedArrays, Use::ScissoredElements, Use::Clear] {
            for open_frame in [true, false] {
                let case = format!("{kind:?}, {what:?}, open frame {open_frame}");
                let flushed = i64::from(what == Use::Clear);
                let (want, fits) = scene(kind, what, open_frame, 1 << 30);
                assert_eq!(fits, (0, flushed), "{case}: it fits: no wait, no submit");
                let (got, waits) = scene(kind, what, open_frame, ROWS / 2);
                assert_eq!(waits, (1, i64::from(open_frame) + flushed), "{case}: one wait");
                assert_eq!(got, want, "{case}");

                /* the control is right itself: each draw once, its own state */
                let draws = |n: usize, target: &str| {
                    let (z, indexed) =
                        (QUADS[n][2].to_bits(), n == 1 && matches!(what, Use::Elements | Use::ScissoredElements));
                    let like = format!("draw into {target}: texture Some({n}), tints [{n}], ");
                    let (z, some) = (format!("{z:x}"), if indexed { "Some([10000, 20002, 30001])" } else { "None" });
                    want.iter().filter(|e| e.starts_with(&like) && e.contains(&z) && e.ends_with(some)).count()
                };
                assert_eq!(draws(0, "the window"), 1, "{case}: {want:#?}");
                assert_eq!(draws(1, "the resource"), usize::from(what != Use::Clear), "{case}: {want:#?}");
                assert_eq!(
                    want.iter().filter(|e| *e == "copy the resource to the rows").count(),
                    1,
                    "{case}: {want:#?}"
                );
                assert_eq!(want.last().map(String::as_str), Some("copy the resource to the rows"), "{case}: {want:#?}");
            }
        }
    }
}

/// A resource that fits in no case: GL_OUT_OF_MEMORY after one wait at most,
/// then without one, and nothing kept. Another image's render resource stays
/// where it is with its bytes, and that image is drawn in it again.
#[test]
fn a_render_resource_that_never_fits_is_out_of_memory_after_one_wait_at_most() {
    for what in [Use::Arrays, Use::Elements, Use::Clear] {
        on_gc7000(|rig| {
            let (a, b) = (image(0x9000_0000, Kind::Texture), image(0x9100_0000, Kind::Renderbuffer));
            let before: Vec<u64> = with_platform(|p| p.allocs.keys().copied().collect());
            bind(a.fb);
            rig.draw(1, false);
            finish();
            no_error("the first image");
            let resource = with_platform(|p| {
                let new: Vec<u64> = p
                    .allocs
                    .iter()
                    .filter(|(at, (_, size))| !before.contains(at) && *size as u64 == ROWS)
                    .map(|(&at, _)| at)
                    .collect();
                assert_eq!(new.len(), 1, "one render resource");
                p.allocs.get_mut(&new[0]).unwrap().0.fill(0x5a5a_1234_5a5a_1234);
                new[0]
            });
            let from = event_count();
            let kept = live();
            rig.hold(SIDE, ROWS / 4, true);
            let use_b = || {
                bind(b.fb);
                match what {
                    Use::Arrays => rig.draw(1, false),
                    Use::Elements => rig.draw(1, true),
                    _ => {
                        clear();
                        // SAFETY: a plain GL call.
                        unsafe { glFlush() };
                    }
                }
                // SAFETY: plain GL calls.
                unsafe {
                    assert_eq!(glGetError(), GL_OUT_OF_MEMORY, "{what:?}");
                    assert_eq!(glGetError(), GL_NO_ERROR, "{what:?}");
                }
            };
            let w = work();
            use_b();
            assert_eq!(work(), (w.0 + 1, w.1 + 1), "{what:?}: one wait");
            assert_eq!(live(), kept, "{what:?}: nothing is kept");
            let w = (work(), kick_waits());
            use_b();
            assert_eq!((work(), kick_waits()), w, "{what:?}: nothing held, so no wait");
            with_platform(|p| {
                let (mem, _) = &p.allocs[&resource];
                assert!(mem.iter().all(|&v| v == 0x5a5a_1234_5a5a_1234), "{what:?}: the first image's resource");
            });
            let seen = rig.events(from, &b);
            assert_eq!(seen.len(), 1, "{what:?}: the window's draw and nothing else: {seen:#?}");

            let from = event_count();
            bind(a.fb);
            rig.draw(1, false);
            finish();
            no_error("the first image again");
            let seen = rig.events(from, &a);
            let (first, last) = ("copy the rows to the resource", "copy the resource to the rows");
            assert_eq!((seen.len(), seen[0].as_str(), seen[2].as_str()), (3, first, last), "{what:?}: {seen:#?}");
            with_platform(|p| {
                let same = |e: &Ev| matches!(e, Ev::Draw { target, .. } if u64::from(*target) == resource);
                assert!(same(&p.events[from + 1]), "{what:?}: drawn in the resource it has");
            });

            /* with memory the second image is drawn after all */
            with_platform(|p| p.limit = 1 << 30);
            bind(b.fb);
            rig.draw(1, false);
            no_error("the second image");
        });
    }
}

/// The wait for the resource of a clear that a swap sends out finds that the
/// frame was lost to a GPU reset: the swap says so, as it does when its own
/// wait finds it.
#[test]
fn a_frame_lost_while_a_swap_sends_out_a_clear_is_context_lost() {
    for lost in [false, true] {
        on_gc7000(|rig| {
            let img = image(0x9000_0000, Kind::Texture);
            finish();
            rig.hold(HELD, ROWS / 2, true);
            bind(img.fb);
            clear();
            with_platform(|p| p.lose_next = lost);
            // SAFETY: the current surface.
            let swapped = unsafe { eglSwapBuffers(rig.dpy, rig.window) };
            // SAFETY: a plain EGL call.
            let error = unsafe { eglGetError() };
            no_error("the clear");
            assert_eq!((swapped, error), if lost { (0, EGL_CONTEXT_LOST) } else { (1, EGL_SUCCESS) });
        });
    }
}

/* ---- the cases: gl_context_create --------------------------------------- */

/// Side of the default surfaces, and the bytes of one's rows.
const BIG: u32 = 512;
const SURFACE: u64 = (BIG * BIG * 4) as u64;

/// Run `case` with a small context of the C entries current, and the bytes a
/// `BIG` square one takes.
fn with_context(case: impl FnOnce(&Rig, u64)) {
    on_gc7000(|rig| {
        let none = core::ptr::null_mut();
        // SAFETY: live handles; no reference to a context is held across the
        // calls; the contexts are destroyed before the display goes.
        unsafe {
            assert_eq!(eglMakeCurrent(rig.dpy, none, none, none), 1);
            /* the pool has two contexts (YAKOGL_MAX_CONTEXTS) */
            assert_eq!(eglDestroyContext(rig.dpy, rig.ctx), 1);
            let before = live();
            let c = context::gl_context_create(BIG, BIG);
            assert!((*c).default_surface_valid);
            let bytes = live() - before;
            assert!(bytes > SURFACE, "the rows and the depth: {bytes}");
            context::gl_context_destroy(c);
            let small = context::gl_context_create(SIDE, SIDE);
            assert!((*small).default_surface_valid);
            glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
            let own = Rig { prog: link(), tex: [texture(SIDE), texture(SIDE)], ..*rig };
            own.draw(0, false);
            finish();
            no_error("the small context");
            case(&own, bytes);
            context::gl_context_destroy(small);
        }
    });
}

/// A context's default surface fits once the frame of the context before it
/// is done; with the colour refused first, and with the depth.
#[test]
fn a_context_created_before_the_gpu_is_done_has_its_surface() {
    for open_frame in [true, false] {
        for depth_refused in [false, true] {
            with_context(|rig, bytes| {
                let what = format!("open frame {open_frame}, depth refused {depth_refused}");
                let kept = live();
                let free = if depth_refused { SURFACE + (bytes - SURFACE) / 2 } else { SURFACE / 2 };
                rig.hold(2 * BIG, free, open_frame);
                let w = work();
                // SAFETY: as `with_context`.
                unsafe {
                    let c = context::gl_context_create(BIG, BIG);
                    assert!((*c).default_surface_valid, "{what}: a default surface");
                    assert_eq!(work(), (w.0 + 1, w.1 + i64::from(open_frame)), "{what}: one wait");
                    assert_eq!(live(), kept + bytes, "{what}: the texture's memory came back");
                    let at = (*c).default_surface.gpu;
                    let own = Rig { prog: link(), tex: [texture(SIDE), texture(SIDE)], ..*rig };
                    let from = event_count();
                    own.draw(1, false);
                    finish();
                    no_error(&what);
                    with_platform(|p| {
                        let Some(Ev::Draw { target, tints, .. }) = p.events[from..].first() else {
                            panic!("{what}: no draw")
                        };
                        assert_eq!((u64::from(*target), tints.as_slice()), (at, &[1][..]), "{what}");
                    });
                    context::gl_context_destroy(c);
                }
            });
        }
    }
}

/// A surface that fits in no case: a context without one, after one wait at
/// most, and no second wait with nothing held. One that fits waits for
/// nothing.
#[test]
fn a_context_whose_surface_never_fits_has_none_and_one_that_fits_waits_for_nothing() {
    with_context(|rig, _| {
        let kept = live();
        rig.hold(SIDE, SURFACE / 4, true);
        let w = work();
        // SAFETY: as `with_context`.
        unsafe {
            let c = context::gl_context_create(BIG, BIG);
            assert!(!c.is_null() && !(*c).default_surface_valid, "no default surface");
            assert_eq!(work(), (w.0 + 1, w.1 + 1), "one wait");
            context::gl_context_destroy(c);
            let at = (work(), kick_waits());
            let d = context::gl_context_create(BIG, BIG);
            assert!(!d.is_null() && !(*d).default_surface_valid, "no default surface");
            assert_eq!((work(), kick_waits()), at, "nothing held, so no wait");
            assert_eq!(live(), kept, "nothing is kept");
            context::gl_context_destroy(d);
        }
    });
    with_context(|rig, bytes| {
        rig.hold(SIDE, bytes, true);
        let at = (work(), kick_waits());
        // SAFETY: as `with_context`.
        unsafe {
            let c = context::gl_context_create(BIG, BIG);
            assert!((*c).default_surface_valid);
            assert_eq!((work(), kick_waits()), at, "it fits: no submit and no wait");
            context::gl_context_destroy(c);
        }
    });
}
