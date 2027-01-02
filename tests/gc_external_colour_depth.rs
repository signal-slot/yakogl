// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: a linear EGLImage colour target beside an owned depth or
//! stencil image is drawn through a tiled render resource and resolved
//! (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! PE_LOGIC_OP SINGLE_BUFFER is the pixel engine's one layout switch for
//! the colour and the depth surface of a draw. Under 1, the value of linear
//! colour rows, the engine writes the depth in rows too, whatever
//! PE_DEPTH_CONFIG says (measured on the Armadillo-X2,
//! `owned::window_depth_offset`), while a depth texture or renderbuffer is
//! described, sampled, blitted and read by the CPU super-tiled. Mesa's
//! etnaviv draws a linear colour buffer through a render-compatible tiled
//! resource and copies it back (etnaviv_resource.c
//! `etna_resource_get_render_compatible`, etnaviv_state.c
//! `etna_update_render_surface`). From the streams submitted:
//!
//! - an EGLImage of a native buffer as a texture and as a renderbuffer, each
//!   beside a depth texture and a depth renderbuffer: SINGLE_BUFFER 2,
//!   SUPER_TILED depth, and a colour address that is not the image's;
//! - the stream ends with the resolve engine's copy of that resource into
//!   the image's own address at its own pitch, and so does the part of a
//!   stream before a draw into another target;
//! - a draw that does not open with a whole clear comes after a copy of the
//!   image's rows into the resource; one that does has none;
//! - an image whose size the resolve engine cannot copy (a width that is
//!   not a multiple of 16, a height not of 4) is drawn the same way, with
//!   both copies through a linear temporary. A model of the two engines runs
//!   those streams when the library waits for them, not before: the image's
//!   pixels are right after a clear, without one, after a render into the
//!   rows, when a stream fills up, and as soon as another target is drawn,
//!   glFlush or eglSwapBuffers returns; no byte outside the image's
//!   rectangle changes, and the resolve engine never touches the rows;
//! - an EGLImage without depth or stencil keeps SINGLE_BUFFER 1 and its own
//!   address, with no copy.
//!
//! What the engines do with the words is a board's to show (gl_test's case
//! of depth beside an EGLImage).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_external_colour_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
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
    /// The GPU address each physical address was mapped at (`p_map_phys`).
    mapped: BTreeMap<u64, u64>,
    /// Every allocation's CPU address and bytes, mapped ones included.
    mem: BTreeMap<u64, (usize, usize)>,
    /// The engines' model ([`Model`]), and the kicks it has not run yet.
    model: Option<Model>,
    queue: Vec<(i64, Vec<u32>)>,
    done: i64,
    /// The cache calls since the model was set: invalidate or flush, the CPU
    /// address and the bytes.
    cache: Vec<(bool, usize, usize)>,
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
        p.mem.insert(gpu, (cpu as usize, mem.len() * 8));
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
        with_platform(|p| {
            p.mem.remove(&m.gpu);
            p.allocs.remove(&m.gpu).map(core::mem::forget)
        });
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// Bytes behind a mapped buffer that are not its own ([`image_is`]).
const GUARD: usize = 4096;

/// The window's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size + GUARD, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).size = size;
            (*out).gpu
        };
        with_platform(|p| {
            if let Some(m) = p.allocs.remove(&gpu) {
                core::mem::forget(m);
            }
            p.mapped.insert(phys, gpu);
        });
    }
    rc
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_flush(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.model.is_some().then(|| p.cache.push((false, cpu as usize, n))));
}

unsafe extern "C" fn p_invd(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.model.is_some().then(|| p.cache.push((true, cpu as usize, n))));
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
        let words = words.to_vec();
        p.fence += 1;
        if p.model.is_some() {
            p.queue.push((p.fence, words.clone()));
        }
        p.kicks.push(words);
        p.fence
    })
}

/// With a model, the GPU is as late as it can be: a kick runs when it is
/// waited for.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        while p.queue.first().is_some_and(|q| q.0 <= fence) {
            let (f, words) = p.queue.remove(0);
            p.run(&words);
            p.done = f;
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| if p.model.is_some() { p.done } else { p.fence })
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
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
    cache_flush: Some(p_flush),
    cache_invd: Some(p_invd),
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

/* ---- what a stream holds -------------------------------------------------- */

/// A draw command or a resolve-engine kick of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Draw {
        /// PE_LOGIC_OP's SINGLE_BUFFER field.
        single_buffer: u32,
        /// PE_DEPTH_CONFIG has SUPER_TILED.
        super_tiled: bool,
        /// PE_PIPE_COLOR_ADDR(0) and PE_COLOR_STRIDE.
        colour: u32,
        stride: u32,
    },
    /// A copy of the resolve engine (RS_CLEAR_CONTROL 0; a fill is left out).
    Copy { config: u32, src: u32, src_stride: u32, dst: u32, dst_stride: u32, window: u32 },
}

/// The draws and copies of the streams submitted since `kicks0`, in order.
fn events_since(kicks0: usize) -> Vec<Ev> {
    with_platform(|p| events(&p.kicks[kicks0..]))
}

fn events(kicks: &[Vec<u32>]) -> Vec<Ev> {
    let mut reg: BTreeMap<u32, u32> = BTreeMap::new();
    let mut out = Vec::new();
    {
        for words in kicks {
            let mut i = 0usize;
            while i < words.len() {
                let w = words[i];
                i += match w & 0xf800_0000 {
                    GC_OP_LOAD_STATE => {
                        let count = ((w >> 16) & 0x3ff) as usize;
                        for (k, v) in words[i + 1..].iter().take(count).enumerate() {
                            let r = (w & 0xffff) * 4 + 4 * k as u32;
                            reg.insert(r, *v);
                            if r == GC_RS_KICKER && reg.get(&GC_RS_CLEAR_CONTROL) == Some(&0) {
                                out.push(Ev::Copy {
                                    config: reg[&GC_RS_CONFIG],
                                    src: reg[&rs_pipe_source_addr(0)],
                                    src_stride: reg[&GC_RS_SOURCE_STRIDE],
                                    dst: reg[&rs_pipe_dest_addr(0)],
                                    dst_stride: reg[&GC_RS_DEST_STRIDE],
                                    window: reg[&GC_RS_WINDOW_SIZE],
                                });
                            }
                        }
                        1 + count
                    }
                    GC_OP_DRAW_INSTANCED => {
                        out.push(Ev::Draw {
                            single_buffer: (reg[&GC_PE_LOGIC_OP] >> 8) & 3,
                            super_tiled: reg[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_SUPER_TILED != 0,
                            colour: reg[&pe_pipe_color_addr(0)],
                            stride: reg[&GC_PE_COLOR_STRIDE],
                        });
                        4
                    }
                    GC_OP_STALL => 2,
                    _ => 1,
                };
                /* commands start on a 64-bit boundary */
                i = i.next_multiple_of(2);
            }
        }
    }
    out
}

/* ---- the engines' model --------------------------------------------------- */

/// What the engines do to one image of `w` x `h` pixels whose rows are at
/// `rows`: a draw into its tiled resource (SINGLE_BUFFER 2) paints the left
/// half, or with number `clear` the whole padded surface; a draw into its
/// rows (SINGLE_BUFFER 1) paints the right half; the resolve engine's copies
/// are run as they are. Draws into other memory paint nothing.
#[derive(Default)]
struct Model {
    rows: u32,
    w: u32,
    h: u32,
    clear: Option<u32>,
    /// The draws into the image so far.
    draws: u32,
    /// What no engine may do.
    faults: Vec<String>,
}

/// The pixel draw `n` paints, the one an application wrote at (x, y), and
/// the byte around the image. The application's has equal red and blue: the
/// GL core exchanges the two before the first render into a texture
/// (`texture::take_pe_order`), which is not this file's subject.
fn painted(n: u32) -> u32 {
    0x4000_0000 + n
}
fn seed(x: u32, y: u32) -> u32 {
    0x8000_0000 | x << 16 | y << 8 | x
}
const AROUND: u8 = 0xee;

/// The byte offset of texel (x, y) in rows, or in 4x4 tiles, of `stride`
/// bytes a row of texels.
fn at(tiled: bool, x: u32, y: u32, stride: u32) -> u32 {
    if tiled {
        (y & !3) * stride + ((x & !3) * 4 + (y & 3) * 4 + (x & 3)) * 4
    } else {
        y * stride + x * 4
    }
}

impl Platform {
    /// The CPU address of the 32-bit texel at `gpu`, inside one allocation.
    fn texel(&self, gpu: u32) -> Option<*mut u32> {
        let (&base, &(cpu, bytes)) = self.mem.range(..=u64::from(gpu)).next_back()?;
        let off = (u64::from(gpu) - base) as usize;
        (off + 4 <= bytes).then(|| (cpu + off) as *mut u32)
    }

    fn run(&mut self, words: &[u32]) {
        let Some(mut m) = self.model.take() else { return };
        for e in events(&[words.to_vec()]) {
            match e {
                Ev::Draw { single_buffer, colour, stride, .. } => {
                    let tiled = single_buffer == 2;
                    if !tiled && colour != m.rows {
                        continue;
                    }
                    let whole = m.clear == Some(m.draws);
                    let (w, h) = if whole { (m.w.next_multiple_of(16), m.h.next_multiple_of(4)) } else { (m.w, m.h) };
                    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                        if !whole && (x < m.w / 2) != tiled {
                            continue;
                        }
                        match self.texel(colour + at(tiled, x, y, stride)) {
                            // SAFETY: inside a live allocation, no other access now.
                            Some(t) => unsafe { *t = painted(m.draws) },
                            None => m.faults.push(format!("a draw outside memory: {e:x?}")),
                        }
                    }
                    m.draws += 1;
                }
                Ev::Copy { config, src, src_stride, dst, dst_stride, window } => {
                    let rows = m.rows..m.rows + self.mem[&u64::from(m.rows)].1 as u32;
                    if rows.contains(&src) || rows.contains(&dst) {
                        m.faults.push(format!("the resolve engine in the image's rows: {e:x?}"));
                    }
                    let (from, to) = (config & GC_RS_SOURCE_TILED != 0, config & GC_RS_DEST_TILED != 0);
                    let stride = |tiled, s: u32| if tiled { s >> 2 } else { s };
                    let (w, h) = (window & 0xffff, window >> 16);
                    if w % 16 != 0 || h % 4 != 0 {
                        m.faults.push(format!("no window of the resolve engine: {e:x?}"));
                    }
                    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                        let s = self.texel(src + at(from, x, y, stride(from, src_stride)));
                        let d = self.texel(dst + at(to, x, y, stride(to, dst_stride)));
                        match (s, d) {
                            // SAFETY: both inside live allocations, no other access now.
                            (Some(s), Some(d)) => unsafe { *d = *s },
                            _ => m.faults.push(format!("a copy outside memory: {e:x?}")),
                        }
                    }
                }
            }
        }
        self.model = Some(m);
    }
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

/// The window's side, and the viewport of every draw.
const SIDE: u32 = 128;
/// The image: a size the resolve engine copies as it is.
const W: u32 = 64;
const H: u32 = 32;

/// Run `case` with the Vivante back end up on the stand-in OSAL, an ES 3
/// context and a linear RGBA8888 window current in it, and the program and
/// the depth test of every draw set.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let dpy = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        dpy
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window(dpy);
        let prog = program(FS);
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
            glEnable(GL_DEPTH_TEST);
            glUseProgram(prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        }
        case();
    }));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        p.model = None;
        p.queue.clear();
        p.cache.clear();
        p.mem.clear();
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// A single-sampled window with a depth buffer, current in a new context.
fn window(dpy: EGLDisplay) {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value; EGL_NONE-terminated
    // lists; a native window description, read during the call.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        let get = |c, a| {
            let mut v = 0;
            assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
            v
        };
        let cfg = all[..n as usize]
            .iter()
            .copied()
            .find(|&c| get(c, EGL_SAMPLES) <= 1 && get(c, EGL_RED_SIZE) == 8 && get(c, EGL_DEPTH_SIZE) == 24)
            .expect("a config");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let mut win = GlesNativeWindow {
            phys: 0x8000_0000,
            width: SIDE,
            height: SIDE,
            stride_bytes: SIDE * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        let s = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!s.is_null(), "a window: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1, "0x{:x}", eglGetError());
    }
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

/* ---- the images ----------------------------------------------------------- */

/// An EGLImage of an application's `w` x `h` buffer of RGBA8888 rows at
/// physical address `phys`, and the GPU address of those rows.
fn native_image(phys: u64, w: u32, h: u32) -> (EGLImage, u32) {
    let pitch = w.next_multiple_of(2);
    let mut native =
        GlesNativeWindow { phys, width: w, height: h, stride_bytes: pitch * 4, format: GLES_NATIVE_FORMAT_RGBA8888 };
    // SAFETY: a live display; a native buffer's description, read during the call.
    let img = unsafe {
        let dpy = eglGetCurrentDisplay();
        eglCreateImageKHR(
            dpy,
            core::ptr::null_mut(),
            EGL_NATIVE_PIXMAP_KHR as EGLenum,
            (&raw mut native).cast(),
            core::ptr::null(),
        )
    };
    assert!(!img.is_null(), "eglCreateImageKHR: 0x{:x}", unsafe { eglGetError() });
    let rows = with_platform(|p| p.mapped[&phys]);
    (img, u32::try_from(rows).expect("a 32-bit address"))
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture,
    Renderbuffer,
}

const KINDS: [Kind; 2] = [Kind::Texture, Kind::Renderbuffer];

/// A framebuffer whose colour attachment is `img` as a texture or as a
/// renderbuffer, with a depth texture, a depth renderbuffer or no depth
/// (`depth` None) of `w` x `h`. It stays bound; its status is the answer.
fn framebuffer(img: EGLImage, colour: Kind, depth: Option<Kind>, w: u32, h: u32) -> (GLuint, GLenum) {
    let (mut fb, mut name) = (0, 0);
    let (w, h) = (w as GLsizei, h as GLsizei);
    // SAFETY: plain GL calls; a live image; no pixels.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match colour {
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
        match depth {
            Some(Kind::Texture) => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, w, h);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, name, 0);
            }
            Some(Kind::Renderbuffer) => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, w, h);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, name);
            }
            None => {}
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{colour:?} with depth {depth:?}");
        (fb, glCheckFramebufferStatus(GL_FRAMEBUFFER))
    }
}

/// A complete framebuffer of an image of `W` x `H` ([`framebuffer`]) and the
/// address of the image's rows.
fn complete(phys: u64, colour: Kind, depth: Option<Kind>) -> (GLuint, u32) {
    let (img, rows) = native_image(phys, W, H);
    let (fb, status) = framebuffer(img, colour, depth, W, H);
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{colour:?} with depth {depth:?}");
    (fb, rows)
}

/// Draw the quad into framebuffer `fb`.
fn draw(fb: GLuint) {
    // SAFETY: plain GL calls; the array set in `on_gc7000`.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// Clear the whole of framebuffer `fb`, colour and depth, then draw the quad.
fn clear_and_draw(fb: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    draw(fb);
}

/// What `f` records, submitted as one stream.
fn recorded(f: impl FnOnce()) -> Vec<Ev> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        let refused = gc_refused_draws();
        let kicks0 = kicks();
        f();
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(gc_refused_draws(), refused, "refused");
        assert_eq!(kicks(), kicks0 + 1, "one stream");
        events_since(kicks0)
    }
}

/// RS_CONFIG of a copy of 32-bit pixels as they are, and the words of a
/// `W` x `H` level: the rows' stride, the tiles' (given times four) and the
/// window.
const A8: u32 = GC_RS_FORMAT_A8R8G8B8 | GC_RS_FORMAT_A8R8G8B8 << 8;
const ROWS_STRIDE: u32 = W * 4;
const TILES_STRIDE: u32 = (W * 4) << 2;
const WINDOW: u32 = H << 16 | W;

/// The draws of `ev` through a render resource, checked: SINGLE_BUFFER 2,
/// SUPER_TILED depth, one colour address that is not `rows`, at a row of
/// `W` pixels. Returns the resource's address.
fn resource_of(ev: &[Ev], rows: u32, what: &str) -> u32 {
    let mut resource = None;
    for e in ev {
        let Ev::Draw { single_buffer, super_tiled, colour, stride } = *e else { continue };
        assert_eq!((single_buffer, super_tiled), (2, true), "{what}: SINGLE_BUFFER 2 and SUPER_TILED depth: {ev:x?}");
        assert_ne!(colour, rows, "{what}: drawn in the image's rows");
        assert_ne!(colour, 0, "{what}");
        assert_eq!(colour % 64, 0, "{what}: a tiled level starts on 64 bytes");
        assert_eq!(stride, ROWS_STRIDE, "{what}: PE_COLOR_STRIDE");
        assert_eq!(*resource.get_or_insert(colour), colour, "{what}: one resource");
    }
    resource.unwrap_or_else(|| panic!("{what}: no draw in {ev:x?}"))
}

/// The copy of resource `r` into the image's rows, and of the rows into it.
fn resolve(r: u32, rows: u32) -> Ev {
    let config = A8 | GC_RS_SOURCE_TILED;
    Ev::Copy { config, src: r, src_stride: TILES_STRIDE, dst: rows, dst_stride: ROWS_STRIDE, window: WINDOW }
}

fn copy_in(r: u32, rows: u32) -> Ev {
    let config = A8 | GC_RS_DEST_TILED;
    Ev::Copy { config, src: rows, src_stride: ROWS_STRIDE, dst: r, dst_stride: TILES_STRIDE, window: WINDOW }
}

fn is_draw(e: &Ev) -> bool {
    matches!(e, Ev::Draw { .. })
}

/* ---- the cases ------------------------------------------------------------ */

/// (a) and (b): every pairing is drawn in a tiled resource under
/// SINGLE_BUFFER 2 with SUPER_TILED depth, and the stream ends with the
/// resolve into the image's own rows at their own pitch.
#[test]
fn an_image_with_depth_is_drawn_in_a_tiled_resource_and_resolved() {
    on_gc7000(|| {
        let mut phys = 0x9000_0000;
        for colour in KINDS {
            for depth in KINDS {
                let what = format!("{colour:?} with a depth {depth:?}");
                phys += 0x10_0000;
                let (fb, rows) = complete(phys, colour, Some(depth));
                let ev = recorded(|| clear_and_draw(fb));
                let r = resource_of(&ev, rows, &what);
                assert_eq!(ev.last(), Some(&resolve(r, rows)), "{what}: the stream ends with the resolve: {ev:x?}");
                let copies = ev.iter().filter(|e| !is_draw(e)).count();
                assert_eq!(copies, 1, "{what}: a whole clear needs no copy in: {ev:x?}");
            }
        }
    });
}

/// (c): a draw that does not clear the whole resource starts from the
/// image's rows; the draws after it in the stream do not copy again.
#[test]
fn a_draw_without_a_clear_starts_with_a_copy_in() {
    on_gc7000(|| {
        for (i, colour) in KINDS.into_iter().enumerate() {
            let (fb, rows) = complete(0x9800_0000 + 0x10_0000 * i as u64, colour, Some(Kind::Renderbuffer));
            let ev = recorded(|| {
                draw(fb);
                draw(fb);
            });
            let r = resource_of(&ev, rows, "no clear");
            assert_eq!(ev.first(), Some(&copy_in(r, rows)), "{colour:?}: the rows first: {ev:x?}");
            assert_eq!(ev.last(), Some(&resolve(r, rows)), "{colour:?}: {ev:x?}");
            assert_eq!(ev.len(), 4, "{colour:?}: one copy in, two draws, one resolve: {ev:x?}");
            /* a scissored clear leaves pixels the draw keeps */
            let ev = recorded(|| {
                // SAFETY: plain GL calls.
                unsafe {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(0, 0, 8, 8);
                    glClear(GL_COLOR_BUFFER_BIT);
                    glDisable(GL_SCISSOR_TEST);
                }
                draw(fb);
            });
            assert_eq!(ev.first(), Some(&copy_in(r, rows)), "{colour:?}: a scissored clear: {ev:x?}");
            assert_eq!(ev.last(), Some(&resolve(r, rows)), "{colour:?}: a scissored clear: {ev:x?}");
        }
    });
}

/// (b) at a target change: the rows are current before a draw into another
/// target, which may sample them, and a draw that comes back copies them in
/// again.
#[test]
fn the_resource_is_resolved_before_a_draw_into_another_target() {
    on_gc7000(|| {
        let (fb, rows) = complete(0xa000_0000, Kind::Texture, Some(Kind::Texture));
        let ev = recorded(|| {
            clear_and_draw(fb);
            draw(0);
            draw(fb);
        });
        let window = |e: &Ev| matches!(e, Ev::Draw { single_buffer: 1, super_tiled: false, .. });
        let at = ev.iter().position(window).unwrap_or_else(|| panic!("no window draw in {ev:x?}"));
        let r = resource_of(&ev[..at], rows, "before the window");
        assert_eq!(ev[at - 1], resolve(r, rows), "resolved before the window's draw: {ev:x?}");
        assert_eq!(ev[at + 1], copy_in(r, rows), "copied in again after it: {ev:x?}");
        assert_eq!(resource_of(&ev[at + 1..], rows, "after the window"), r, "the image's one resource");
        assert_eq!(ev.last(), Some(&resolve(r, rows)), "{ev:x?}");
        assert_eq!(ev.len(), at + 4, "{ev:x?}");
    });
}

/// Sizes the resolve engine cannot copy; the last has a column of padding.
const UNALIGNED: [(u32, u32); 4] = [(60, 32), (64, 30), (50, 50), (61, 33)];

/// An application's image of an unaligned size under the engines' model.
struct Unaligned {
    w: u32,
    h: u32,
    pitch: u32,
    /// The rows' CPU address.
    cpu: usize,
    img: EGLImage,
    /// The image beside depth.
    fb: GLuint,
}

/// The image with its own texels ([`seed`]) in its rows and [`AROUND`] in every other byte, in a complete framebuffer with depth, and
/// the model of the engines on. `clear` is [`Model::clear`].
fn unaligned(phys: u64, (w, h): (u32, u32), colour: Kind, clear: Option<u32>) -> Unaligned {
    let (img, rows) = native_image(phys, w, h);
    let pitch = w.next_multiple_of(2);
    let (fb, status) = framebuffer(img, colour, Some(Kind::Renderbuffer), w, h);
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{colour:?} {w}x{h} with depth");
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let cpu = with_platform(|p| {
        let (cpu, bytes) = p.mem[&u64::from(rows)];
        // SAFETY: the mapping's own bytes; nothing else uses them now.
        unsafe {
            core::ptr::write_bytes(cpu as *mut u8, AROUND, bytes);
            for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                *((cpu + (y * pitch + x) as usize * 4) as *mut u32) = seed(x, y);
            }
        }
        p.done = p.fence;
        p.cache.clear();
        p.model = Some(Model { rows, w, h, clear, ..Model::default() });
        cpu
    });
    Unaligned { w, h, pitch, cpu, img, fb }
}

/// The image's memory: `want(x, y)` in its rectangle, [`AROUND`] in every
/// other byte of the mapping and behind it, and nothing the engines may not
/// do.
fn image_is(u: &Unaligned, want: impl Fn(u32, u32) -> u32, what: &str) {
    let what = format!("{what}, {}x{} at {}", u.w, u.h, u.pitch);
    with_platform(|p| {
        let m = p.model.as_ref().expect("a model");
        assert!(m.faults.is_empty(), "{what}: {}", m.faults[0]);
    });
    let words = (u.pitch * u.h) as usize + GUARD / 4;
    // SAFETY: the mapping and its guard (`p_map_phys`).
    let mem = unsafe { core::slice::from_raw_parts(u.cpu as *const u32, words) };
    for (i, &got) in mem.iter().enumerate() {
        let (x, y) = (i as u32 % u.pitch, i as u32 / u.pitch);
        let inside = x < u.w && y < u.h;
        let want = if inside { want(x, y) } else { u32::from_ne_bytes([AROUND; 4]) };
        assert_eq!(got, want, "{what}: ({x}, {y}), inside {inside}: {got:#x}, not {want:#x}");
    }
}

/// No GL error and no refused draw while `f` runs.
fn clean(f: impl FnOnce()) {
    let refused = gc_refused_draws();
    f();
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR);
    assert_eq!(gc_refused_draws(), refused, "refused");
}

/// (d): the resolve engine copies windows of 16 x 4 pixels and the image's
/// rows have no padding, so an image of another size takes both copies
/// through a temporary. After a whole clear: the clear and the draw arrive,
/// in one stream with no copy in, and nothing beside the image changes.
#[test]
fn an_unaligned_image_gets_its_pixels_and_nothing_beside_them() {
    on_gc7000(|| {
        for (i, size) in UNALIGNED.into_iter().enumerate() {
            for (k, colour) in KINDS.into_iter().enumerate() {
                let u = unaligned(0xa800_0000 + 0x10_0000 * (2 * i + k) as u64, size, colour, Some(0));
                let ev = recorded(|| clear_and_draw(u.fb));
                assert_eq!(ev.iter().filter(|e| !is_draw(e)).count(), 1, "{colour:?}: only the copy out: {ev:x?}");
                let want = |x, _| if x < u.w / 2 { painted(1) } else { painted(0) };
                image_is(&u, want, &format!("{colour:?}, cleared"));
                /* without depth the same image is drawn in its rows */
                let (_, status) = framebuffer(u.img, colour, None, u.w, u.h);
                assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{colour:?} without depth");
            }
        }
    });
}

/// (d) without a clear: the draw keeps the image's own texels where it does
/// not write, and both CPU copies go through the cache.
#[test]
fn an_unaligned_image_is_loaded_before_a_draw_without_a_clear() {
    on_gc7000(|| {
        for (i, size) in UNALIGNED.into_iter().enumerate() {
            for (k, colour) in KINDS.into_iter().enumerate() {
                let u = unaligned(0xa900_0000 + 0x10_0000 * (2 * i + k) as u64, size, colour, None);
                let ev = recorded(|| {
                    draw(u.fb);
                    draw(u.fb);
                });
                assert_eq!(ev.len(), 4, "{colour:?}: one copy in, two draws, one copy out: {ev:x?}");
                image_is(&u, |x, y| if x < u.w / 2 { painted(1) } else { seed(x, y) }, &format!("{colour:?}, loaded"));
                let Some(&Ev::Copy { src: pad, .. }) = ev.first() else { panic!("no copy in: {ev:x?}") };
                with_platform(|p| {
                    let (pad, _) = p.mem[&u64::from(pad)];
                    let pad_bytes = (u.w.next_multiple_of(16) * u.h.next_multiple_of(4) * 4) as usize;
                    let rows_bytes = (((u.h - 1) * u.pitch + u.w) * 4) as usize;
                    let pos = |invd, cpu, n| {
                        let hit = |c: &(bool, usize, usize)| c.0 == invd && c.1 <= cpu && c.1 + c.2 >= cpu + n;
                        (p.cache.iter().position(hit), p.cache.iter().rposition(hit))
                    };
                    let (rows_in, _) = pos(true, u.cpu, rows_bytes);
                    let (pad_out, _) = pos(false, pad, pad_bytes);
                    let (_, pad_in) = pos(true, pad, pad_bytes);
                    let (_, rows_out) = pos(false, u.cpu, rows_bytes);
                    let order = [rows_in, pad_out, pad_in, rows_out];
                    assert!(order.iter().all(Option::is_some), "a cache call is missing: {order:?}");
                    assert!(order.is_sorted(), "the cache calls' order: {order:?}");
                });
            }
        }
    });
}

/// (d): a render into the rows themselves (the image without depth) that is
/// still in the open stream is in the image before the CPU reads it.
#[test]
fn an_unaligned_image_is_loaded_after_a_render_into_its_rows() {
    on_gc7000(|| {
        let u = unaligned(0xaa00_0000, (50, 50), Kind::Texture, None);
        let (plain, status) = framebuffer(u.img, Kind::Texture, None, u.w, u.h);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE);
        // SAFETY: a plain GL call.
        let finish = || unsafe { glFinish() };
        clean(|| {
            draw(plain);
            draw(u.fb);
            finish();
        });
        image_is(&u, |x, _| if x < u.w / 2 { painted(1) } else { painted(0) }, "rows, resource");
        clean(|| {
            draw(u.fb);
            draw(plain);
            finish();
        });
        image_is(&u, |x, _| if x < u.w / 2 { painted(2) } else { painted(3) }, "resource, rows");
    });
}

/// (d): the rows are current as soon as the image is left: when a draw into
/// another target, which may sample them, glFlush or eglSwapBuffers returns.
#[test]
fn an_unaligned_image_is_current_once_it_is_left() {
    on_gc7000(|| {
        type Leave = fn();
        let ways: [(&str, Leave); 3] = [
            ("a draw into the window", || draw(0)),
            // SAFETY: plain GL and EGL calls with a current surface.
            ("glFlush", || unsafe { glFlush() }),
            ("eglSwapBuffers", || unsafe {
                assert_eq!(eglSwapBuffers(eglGetCurrentDisplay(), eglGetCurrentSurface(EGL_DRAW)), 1);
            }),
        ];
        for (i, (what, leave)) in ways.into_iter().enumerate() {
            let u = unaligned(0xab00_0000 + 0x10_0000 * i as u64, (50, 50), Kind::Texture, None);
            clean(|| {
                draw(u.fb);
                leave();
            });
            image_is(&u, |x, y| if x < u.w / 2 { painted(0) } else { seed(x, y) }, what);
            // SAFETY: a plain GL call: the next image starts with no stream open.
            unsafe { glFinish() };
        }
    });
}

/// (d): a stream that fills up in the middle of the image's draws goes on in
/// the next one from the pixels drawn so far.
#[test]
fn an_unaligned_image_keeps_its_pixels_when_a_stream_fills_up() {
    on_gc7000(|| {
        let u = unaligned(0xac00_0000, (50, 50), Kind::Renderbuffer, None);
        let (kicks0, mut draws) = (kicks(), 0);
        clean(|| {
            while kicks() < kicks0 + 2 {
                // SAFETY: a plain GL call; new state every draw.
                unsafe { glViewport(0, 0, 64 + (draws % 2) as GLsizei, SIDE as GLsizei) };
                draw(u.fb);
                draws += 1;
                assert!(draws < 100_000, "the stream never fills up");
            }
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
        });
        image_is(&u, |x, y| if x < u.w / 2 { painted(draws - 1) } else { seed(x, y) }, "a full stream");
    });
}

/// (e): an EGLImage with no depth or stencil image keeps its rows as the
/// target, SINGLE_BUFFER 1, and no copy.
#[test]
fn an_image_without_depth_keeps_single_buffer_1_and_its_own_address() {
    on_gc7000(|| {
        for (i, colour) in KINDS.into_iter().enumerate() {
            let (fb, rows) = complete(0xb000_0000 + 0x10_0000 * i as u64, colour, None);
            let ev = recorded(|| {
                clear_and_draw(fb);
                draw(fb);
            });
            assert!(ev.iter().any(is_draw), "{colour:?}: {ev:x?}");
            for e in &ev {
                let Ev::Draw { single_buffer, super_tiled, colour: addr, .. } = *e else {
                    panic!("{colour:?}: a copy without depth: {ev:x?}")
                };
                assert_eq!((single_buffer, super_tiled, addr), (1, false, rows), "{colour:?}: {ev:x?}");
            }
        }
    });
}
