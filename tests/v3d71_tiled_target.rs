// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A colour target that is sampled is rendered into its tiled image on the
//! V3D 7.1 table (issue #34069; src/v3d/table71tex.rs, "A rendered colour
//! target's home image"): after the first sample, no frame copies it, and
//! every CPU reader of the texture still sees what was rendered
//! (docs/notes/v3d-lazy-raster.md, "V3D 7.1").
//!
//! GL calls go through `yakogl_backend_v3d71` on the OSAL mock of
//! tests/v3d71_table_rig/mod.rs, which runs no job. So this file puts a
//! **stand-in GPU** behind the mock's `submit`: it reads the job's render
//! list (written by the real driver/src/v3d/v3d_job71.c) for the frame size
//! and the colour loads and stores, starts each render target's tile buffer
//! from what the job loads (by the packet's memory format: raster rows at
//! its stride, or a tiled level untiled with Mesa's `v3d_load_tiled_image`)
//! or from a "cleared" colour, draws the picture of the current [`Paint`]
//! over all of it or its left half, and stores it where and how the store
//! packet says. A picture that reaches a reader is then one the job stored
//! and the table brought back, not one the test wrote itself.
//!
//! What a draw samples is read from the job: the image it names
//! (`table71::sampled_by`), untiled.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_tiled_target
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//!
//! ES 3.0 only: two draw buffers, glBlitFramebuffer, transform feedback.
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
#![cfg(not(feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use v3d71_table_rig::{gpu_read, gpu_write, kicks, live_allocs, log_lines, logs_with, rig, set_tfu_rc, Kick, Rig};
use v3d71_table_rig::{GPU_BASE, GPU_BYTES};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalOps};
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::table71tex::{CopyInfo, HOME_IMAGES};
use yakogl::v3d::{texfill71, texglue71, texture71};

/// The side of the window and of every render target.
const T: u32 = 64;
/// The levels of a `T` x `T` chain.
const CHAIN: u32 = 7;

/* ---- the pictures --------------------------------------------------------------------- */

/// Texel (x, y) of the picture of `phase`: constant over each 2x2 block, so
/// that level 1 of it is the same whatever the filter rounds.
fn texel(phase: u8, x: u32, y: u32) -> [u8; 4] {
    let (bx, by, p) = (x / 2, y / 2, u32::from(phase));
    [(bx * 7 + p * 29) as u8, (by * 5 + p * 7) as u8, ((bx ^ by) * 11 + p) as u8, 0xff]
}

/// The picture of `phase`: `h` rows of `w` texels, no padding.
fn picture_of(phase: u8, w: u32, h: u32) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(phase, x, y))).collect()
}

fn picture(phase: u8) -> Vec<u8> {
    picture_of(phase, T, T)
}

/// Level 1 of the picture of `phase`.
fn picture_level1(phase: u8) -> Vec<u8> {
    (0..T / 2).flat_map(|y| (0..T / 2).flat_map(move |x| texel(phase, 2 * x, 2 * y))).collect()
}

/// What a render target holds that no job loaded or drew.
const CLEARED: [u8; 4] = [0x11, 0x22, 0x33, 0x44];

/* ---- the stand-in GPU ----------------------------------------------------------------- */

/// What the jobs submitted from now on draw: the picture of `phase` (render
/// target n: of `phase + 16 n`) over the whole frame or its left half.
#[derive(Clone, Copy)]
struct Paint {
    phase: u8,
    half: bool,
}

static PAINT: Mutex<Option<Paint>> = Mutex::new(None);

/// The jobs submitted from now on come from draws into a framebuffer
/// object (not the window).
static TARGET: Mutex<bool> = Mutex::new(false);

fn set_paint(p: Option<Paint>) {
    *PAINT.lock().unwrap_or_else(|e| e.into_inner()) = p;
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = p.is_some();
}

/// One colour load or store of a job: `Load Tile Buffer General` (30) and
/// `Store Tile Buffer General` (29) of v3d_packet.xml, version 71.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    rt: u8,
    address: u32,
    /// `V3D_MEMORY_FORMAT_*`: 0 raster, 1 LINEARTILE, 2 and 3 UB-linear, 4
    /// and 5 UIF.
    memory_format: u32,
    /// `Height in UB or Stride`.
    field: u32,
}

/// A job the stand-in ran.
#[derive(Clone, Debug)]
struct Job {
    width: u32,
    height: u32,
    loads: Vec<Move>,
    stores: Vec<Move>,
    painted: bool,
    /// Submitted by a draw into a framebuffer object ([`Target::draw_into`]).
    target: bool,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn jobs() -> Vec<Job> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

const COMMON: u8 = 121;
const GENERIC_TILE_LIST: u8 = 20;
const STORE: u8 = 29;
const LOAD: u8 = 30;
const PACKET_BYTES: usize = 13;

fn parse(k: &Kick) -> Job {
    let rcl = k.rcl();
    /* `Tile Rendering Mode Cfg (Common)` opens the render list: the image
     * width at bit 8 and the height at bit 24 of its body */
    assert_eq!(rcl[0], COMMON, "the render list starts with the common configuration");
    let body = u64::from_le_bytes(rcl[1..9].try_into().unwrap());
    let (width, height) = ((body >> 8) as u32 & 0xffff, (body >> 24) as u32 & 0xffff);
    let word = |i: usize| u32::from_le_bytes(rcl[i..i + 4].try_into().unwrap());
    let (start, end) = (0..rcl.len().saturating_sub(8))
        .filter(|&i| rcl[i] == GENERIC_TILE_LIST)
        .map(|i| (word(i + 1), word(i + 5)))
        .find(|&(s, e)| s >= GPU_BASE && s < e && ((e - GPU_BASE) as usize) <= GPU_BYTES && e - s < 4096)
        .expect("the render list names no generic tile list");
    let l = k.at(start, (end - start) as usize);
    let of = |code: u8| {
        (0..l.len().saturating_sub(PACKET_BYTES - 1))
            .filter(|&i| l[i] == code && l[i + 1] & 0xf < 8)
            .map(|i| {
                let b = u64::from_le_bytes(l[i + 1..i + 9].try_into().unwrap());
                Move {
                    rt: (b & 0xf) as u8,
                    address: u32::from_le_bytes(l[i + 9..i + 13].try_into().unwrap()),
                    memory_format: (b >> 4) as u32 & 7,
                    field: (b >> 28) as u32 & 0xf_ffff,
                }
            })
            /* a byte of another packet with the same value names no memory */
            .filter(|m| m.address >= GPU_BASE && ((m.address - GPU_BASE) as usize) < GPU_BYTES && m.memory_format <= 5)
            .collect()
    };
    Job { width, height, loads: of(LOAD), stores: of(STORE), painted: false, target: false }
}

/// The level-0 slice of a `w` x `h` RGBA8 image, which a packet of
/// `memory_format` must describe.
fn slice_of(m: &Move, w: u32, h: u32) -> texture71::Slice {
    let s = texture71::layout(w, h, 1, 4, 1).expect("a layout").slices[0];
    assert_eq!(s.tiling as u32, m.memory_format, "the packet's memory format is the layout's tiling: {m:x?}");
    if m.memory_format >= 4 {
        assert_eq!(m.field * 8, s.padded_height, "a UIF packet gives the padded height in UIF blocks: {m:x?}");
    } else {
        assert_eq!(m.field, 0, "LINEARTILE and UB-linear packets give no height: {m:x?}");
    }
    s
}

/// `struct pipe_box` for the whole of a `w` x `h` level.
fn whole(w: u32, h: u32) -> [i32; 5] {
    [0, w as i32, 0, h as i32, 1 << 16]
}

/// The `w` x `h` pixels the GPU would load through `m`.
fn load(m: &Move, w: u32, h: u32) -> Vec<u8> {
    if m.memory_format == 0 {
        let rows = gpu_read(m.address, (m.field * h) as usize);
        return rows.chunks(m.field as usize).flat_map(|r| r[..(w * 4) as usize].to_vec()).collect();
    }
    let s = slice_of(m, w, h);
    let mut image = gpu_read(m.address, s.size as usize);
    let mut out = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the level's bytes and a raster buffer of `h` rows of `w` texels.
    unsafe {
        v3d71_table_rig::v3d_load_tiled_image(
            out.as_mut_ptr() as *mut c_void,
            w * 4,
            image.as_mut_ptr() as *mut c_void,
            s.stride,
            s.tiling as i32,
            4,
            s.padded_height,
            whole(w, h).as_ptr() as *const c_void,
        )
    };
    out
}

/// Store `px`, `w` x `h` pixels, where and how `m` says.
fn store(m: &Move, w: u32, h: u32, px: &[u8]) {
    if m.memory_format == 0 {
        for (y, row) in px.chunks((w * 4) as usize).enumerate() {
            gpu_write(m.address + y as u32 * m.field, row);
        }
        return;
    }
    let s = slice_of(m, w, h);
    let mut image = gpu_read(m.address, s.size as usize);
    let mut px = px.to_vec();
    // SAFETY: as in `load`, the other way.
    unsafe {
        v3d71_table_rig::v3d_store_tiled_image(
            image.as_mut_ptr() as *mut c_void,
            s.stride,
            px.as_mut_ptr() as *mut c_void,
            w * 4,
            s.tiling as i32,
            4,
            s.padded_height,
            whole(w, h).as_ptr() as *const c_void,
        )
    };
    gpu_write(m.address, &image);
}

/// Run the job just submitted.
fn run(k: &Kick) {
    let mut job = parse(k);
    let paint = *PAINT.lock().unwrap_or_else(|e| e.into_inner());
    job.painted = paint.is_some();
    job.target = *TARGET.lock().unwrap_or_else(|e| e.into_inner());
    let (w, h) = (job.width, job.height);
    for st in &job.stores {
        let mut px = match job.loads.iter().find(|l| l.rt == st.rt) {
            Some(l) => load(l, w, h),
            None => CLEARED.repeat((w * h) as usize),
        };
        if let Some(p) = paint {
            let right = if p.half { w / 2 } else { w };
            for y in 0..h {
                for x in 0..right {
                    let at = ((y * w + x) * 4) as usize;
                    px[at..at + 4].copy_from_slice(&texel(p.phase.wrapping_add(16 * st.rt), x, y));
                }
            }
        }
        store(st, w, h, &px);
    }
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push(job);
}

type Submit = unsafe extern "C" fn(*const c_void, usize) -> i64;
static MOCK_SUBMIT: OnceLock<Submit> = OnceLock::new();

/// The mock's submit (it records the job and the memory as the job finds
/// it), then the stand-in GPU.
unsafe extern "C" fn submit(desc: *const c_void, len: usize) -> i64 {
    // SAFETY: the library's arguments, passed on.
    let fence = unsafe { (MOCK_SUBMIT.get().expect("installed"))(desc, len) };
    if fence > 0 {
        run(kicks().last().expect("the job just recorded"));
    }
    fence
}

/// eglInitialize asks the OSAL to come up; the mock is up.
unsafe extern "C" fn init(_platform_arg: *mut c_void) -> i32 {
    0
}

/// The rig's OSAL with the stand-in GPU behind its submit.
fn osal_with_gpu() -> &'static OsalOps {
    static OPS: OnceLock<OsalOps> = OnceLock::new();
    OPS.get_or_init(|| {
        let mock = yakogl::osal::ops().expect("the rig installed its OSAL");
        MOCK_SUBMIT.get_or_init(|| mock.submit.expect("the mock submits"));
        OsalOps { init: Some(init), submit: Some(submit), ..*mock }
    })
}

/* ---- the GL calls --------------------------------------------------------------------- */

const VS: &str = "#version 300 es\nin vec4 a_pos;\nin vec2 a_uv;\nout vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_PAINT: &str = "#version 300 es\nprecision mediump float;\nin vec2 v_uv;\n\
                        layout(location = 0) out vec4 o_0;\nlayout(location = 1) out vec4 o_1;\n\
                        void main() { o_0 = vec4(v_uv, 0.5, 1.0); o_1 = vec4(0.5, v_uv, 1.0); }\n\0";
const FS_SAMPLE: &str = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_a;\nin vec2 v_uv;\n\
                         out vec4 o_0;\nvoid main() { o_0 = texture(u_a, v_uv); }\n\0";
/// Transform feedback: the vertex shader fetches the texture on the CPU.
const VS_FETCH: &str = "#version 300 es\nin vec4 a_pos;\nuniform sampler2D u_a;\nout vec4 v_texel;\n\
                        void main() { gl_Position = a_pos; v_texel = texelFetch(u_a, ivec2(5, 9), 0); }\n\0";
const FS_NONE: &str = "#version 300 es\nprecision mediump float;\nout vec4 o_0;\n\
                       void main() { o_0 = vec4(1.0); }\n\0";

/// The EGL objects, the programs and the quad of a test; torn down when
/// dropped, before the rig shuts the table down.
struct Gl {
    dpy: EGLDisplay,
    surface: EGLSurface,
    ctx: EGLContext,
    paint: GLuint,
    sample: GLuint,
    _rig: Rig,
}

unsafe fn program(vs: &str, fs: &str, varyings: &[&std::ffi::CStr]) -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    if !varyings.is_empty() {
        let names: Vec<*const GLchar> = varyings.iter().map(|v| v.as_ptr()).collect();
        glTransformFeedbackVaryings(prog, names.len() as GLsizei, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
    }
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        set_paint(None);
        JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        // SAFETY: statics, under the rig's lock; EGL calls with live handles
        // and EGL_NONE-terminated lists; then plain GL calls on the context
        // made current.
        unsafe {
            osal_set_ops(osal_with_gpu());
            let dpy = eglGetDisplay(core::ptr::null_mut());
            assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "{:?}", log_lines());
            #[rustfmt::skip]
            let list = [
                EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
                EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_NONE,
            ];
            let (mut cfg, mut n): (EGLConfig, _) = (core::ptr::null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
            assert_eq!(n, 1, "a pbuffer config");
            let size = [EGL_WIDTH, T as EGLint, EGL_HEIGHT, T as EGLint, EGL_NONE];
            let surface = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
            let version = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
            let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
            assert_eq!(eglMakeCurrent(dpy, surface, surface, ctx), 1, "{:?}", log_lines());

            let (paint, sample) = (program(VS, FS_PAINT, &[]), program(VS, FS_SAMPLE, &[]));
            let v: [[f32; 6]; 6] = [
                [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
                [1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
                [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
                [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
                [-1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
            ];
            let mut vbo: GLuint = 0;
            glGenBuffers(1, &mut vbo);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            let bytes = core::mem::size_of_val(&v) as GLsizeiptr;
            glBufferData(GL_ARRAY_BUFFER, bytes, v.as_ptr() as *const c_void, GL_STATIC_DRAW);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
            glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
            glEnableVertexAttribArray(0);
            glEnableVertexAttribArray(1);
            no_errors("the set-up");
            Gl { dpy, surface, ctx, paint, sample, _rig: rig }
        }
    }

    /// Sample `t` into the window and wait: level 0 of the image the job
    /// sampled, untiled. The jobs recorded before are submitted first, with
    /// the paint they were drawn under.
    fn sample(&self, t: &Target) -> Vec<u8> {
        self.sample_level(t, 0)
    }

    fn sample_level(&self, t: &Target, level: u32) -> Vec<u8> {
        // SAFETY: the context is current.
        unsafe {
            glFlush();
            set_paint(None);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glViewport(0, 0, T as GLsizei, T as GLsizei);
            glUseProgram(self.sample);
            glBindTexture(GL_TEXTURE_2D, t.tex);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            no_errors("the sampling draw");
            glFinish();
        }
        let sampled = table71::sampled_by(kicks().len() as u32).expect("the sampling job");
        assert_eq!(sampled.len(), 1, "one image is sampled");
        let levels = if t.mips { CHAIN } else { 1 };
        let layout = texture71::layout(T, T, levels, 4, 1).unwrap();
        let s = layout.slices[level as usize];
        let mut image = gpu_read(sampled[0], layout.size as usize);
        let (w, h) = (T >> level, T >> level);
        let mut out = vec![0u8; (w * h * 4) as usize];
        // SAFETY: the level's bytes and a raster buffer of its size.
        unsafe {
            v3d71_table_rig::v3d_load_tiled_image(
                out.as_mut_ptr() as *mut c_void,
                w * 4,
                image.as_mut_ptr().add(s.offset as usize) as *mut c_void,
                s.stride,
                s.tiling as i32,
                4,
                s.padded_height,
                whole(w, h).as_ptr() as *const c_void,
            )
        };
        out
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        let none = core::ptr::null_mut();
        // SAFETY: the handles `new` made, under the rig's lock.
        unsafe {
            eglMakeCurrent(self.dpy, none, none, none);
            eglDestroyContext(self.dpy, self.ctx);
            eglDestroySurface(self.dpy, self.surface);
            eglTerminate(self.dpy);
        }
        set_paint(None);
    }
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

/// A `T` x `T` RGBA8 texture and a framebuffer it is the colour attachment
/// of.
struct Target {
    tex: GLuint,
    fbo: GLuint,
    /// The texture storage's GPU address (level 0 first).
    base: u32,
    /// Sampled with a mipmap filter, its chain made by `glGenerateMipmap`.
    mips: bool,
}

/// An RGBA8 texture of side `side` with no texels yet, and its storage.
unsafe fn texture(side: u32, mips: bool) -> (GLuint, u32) {
    let before = live_allocs();
    let mut tex: GLuint = 0;
    glGenTextures(1, &mut tex);
    glBindTexture(GL_TEXTURE_2D, tex);
    let (s, none) = (side as GLsizei, core::ptr::null());
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, none);
    let new: Vec<_> = live_allocs().into_iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(new.len(), 1, "the texture's storage: {new:?}");
    let min = if mips { GL_LINEAR_MIPMAP_LINEAR } else { GL_LINEAR };
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    (tex, new[0].0)
}

/// A framebuffer with level `level` of `tex` as its colour attachment.
unsafe fn fbo_of(tex: GLuint, level: GLint) -> GLuint {
    let mut fbo: GLuint = 0;
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    fbo
}

impl Target {
    fn new(mips: bool) -> Target {
        // SAFETY: the context is current.
        unsafe {
            let (tex, base) = texture(T, mips);
            Target { tex, fbo: fbo_of(tex, 0), base, mips }
        }
    }

    /// Draw the picture of `phase` into framebuffer `fbo`, `side` wide: the
    /// job stays open, and is submitted under this paint.
    fn paint_into(g: &Gl, fbo: GLuint, side: u32, p: Paint) {
        Self::draw_into(g, fbo, side, Some(p));
    }

    /// A draw into framebuffer `fbo` that the stand-in GPU draws `p` for,
    /// or nothing: the job then stores what it loaded.
    fn draw_into(g: &Gl, fbo: GLuint, side: u32, p: Option<Paint>) {
        // SAFETY: the context is current.
        unsafe {
            glFlush();
            set_paint(p);
            *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = true;
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glViewport(0, 0, side as GLsizei, side as GLsizei);
            glUseProgram(g.paint);
            glDrawArrays(GL_TRIANGLES, 0, 6);
        }
        no_errors("the render");
    }

    fn render(&self, g: &Gl, phase: u8) {
        Self::paint_into(g, self.fbo, T, Paint { phase, half: false });
    }

    /// The left half alone: the job loads the rest.
    fn render_half(&self, g: &Gl, phase: u8) {
        Self::paint_into(g, self.fbo, T, Paint { phase, half: true });
    }

    fn generate(&self) {
        // SAFETY: the context is current.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, self.tex);
            glGenerateMipmap(GL_TEXTURE_2D);
        }
        no_errors("glGenerateMipmap");
    }

    /// Render, sample, render: the second render goes into the image the
    /// sample made, and is left open.
    fn at_home(g: &Gl, mips: bool) -> Target {
        let t = Target::new(mips);
        t.render(g, 1);
        if mips {
            t.generate();
        }
        assert_eq!(g.sample(&t), picture(1), "the first sample copies the render");
        t.render(g, 2);
        assert!(t.home().is_some(), "the second render goes into the copy: {:?}", t.copies());
        t
    }

    /// Every copy of the texture the table lists, dead ones included.
    fn copies(&self) -> Vec<CopyInfo> {
        table71::texture_copies().into_iter().filter(|c| c.base_gpu == u64::from(self.base)).collect()
    }

    /// The image the jobs render into, if there is one.
    fn home(&self) -> Option<CopyInfo> {
        self.copies().into_iter().find(|c| c.home && !c.dead)
    }

    /// The rows of level 0 in the GL core's storage, which is stale while
    /// the target has a home image.
    fn storage(&self) -> Vec<u8> {
        gpu_read(self.base, (T * T * 4) as usize)
    }
}

/// glReadPixels of the whole of framebuffer `fbo`, `side` wide.
fn read_fbo(fbo: GLuint, side: u32) -> Vec<u8> {
    let mut out = vec![0u8; (side * side * 4) as usize];
    // SAFETY: the context is current; `out` holds the rows asked for.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let s = side as GLsizei;
        glReadPixels(0, 0, s, s, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
    }
    no_errors("glReadPixels");
    out
}

/// The last job into a texture's framebuffer: the window's are the
/// sampling draws'.
fn last_job() -> Job {
    jobs().into_iter().rev().find(|j| j.target).expect("a job into a framebuffer object")
}

/// Where the last job that drew a picture stored render target 0.
fn last_store() -> Move {
    let j = jobs().into_iter().rev().find(|j| j.painted).expect("a painted job");
    *j.stores.iter().find(|s| s.rt == 0).expect("render target 0 is stored")
}

fn in_copy(m: &Move, c: &CopyInfo) -> bool {
    m.address >= c.gpu && ((m.address - c.gpu) as usize) < c.bytes
}

fn same(got: &[u8], want: &[u8], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    if let Some(i) = (0..got.len() / 4).find(|&i| got[i * 4..i * 4 + 4] != want[i * 4..i * 4 + 4]) {
        panic!("{what}: texel {i} is {:?}, not {:?}", &got[i * 4..i * 4 + 4], &want[i * 4..i * 4 + 4]);
    }
}

/* ---- the loop ------------------------------------------------------------------------- */

/// glmark2 terrain's and refract's frame: render, glGenerateMipmap, sample.
/// The first frame tiles the render into a copy; from the second on the job
/// stores into that copy, the chain is made in it and the draw samples it.
#[test]
fn render_mipmap_sample_copies_nothing_after_the_first_frame() {
    let g = Gl::new();
    let t = Target::new(true);
    let mut first: Option<CopyInfo> = None;
    for frame in 1..=4u8 {
        t.render(&g, frame);
        t.generate();
        same(&g.sample(&t), &picture(frame), &format!("frame {frame}: the draw samples this render"));
        let copies = t.copies();
        assert_eq!(copies.len(), 1, "frame {frame}: one copy, none made and none dead: {copies:?}");
        assert!(copies[0].chain, "frame {frame}: the chain is in it");
        let store = last_store();
        match first {
            None => {
                assert_eq!((store.address, store.memory_format), (t.base, 0), "frame 1 is stored raster");
                first = Some(copies[0]);
            }
            Some(c) => {
                assert_eq!(copies[0], CopyInfo { home: true, ..c }, "frame {frame}: the same copy, now the image");
                assert!(in_copy(&store, &c) && store.memory_format != 0, "frame {frame} is stored tiled: {store:x?}");
                same(&t.storage(), &picture(1), &format!("frame {frame}: nothing writes the raster storage"));
            }
        }
    }
    assert_eq!(table71::tiled_targets(), (1, 0), "one target went tiled, nothing was written back");
    assert_eq!(v3d71_table_rig::tfu_jobs().len(), 4, "each frame's chain is one TFU job");
}

/// glmark2 desktop's frame: render, sample, no chain.
#[test]
fn render_sample_copies_nothing_after_the_first_frame() {
    let g = Gl::new();
    let t = Target::new(false);
    t.render(&g, 1);
    same(&g.sample(&t), &picture(1), "frame 1");
    let first = t.copies();
    assert_eq!(first.len(), 1, "{first:?}");
    for frame in 2..=4u8 {
        t.render(&g, frame);
        same(&g.sample(&t), &picture(frame), &format!("frame {frame}"));
        assert_eq!(t.copies(), [CopyInfo { home: true, ..first[0] }], "frame {frame}: no copy is made");
    }
    assert_eq!(table71::tiled_targets(), (1, 0));
}

/* ---- the readers ---------------------------------------------------------------------- */

/// glReadPixels: level 0 comes back once, and the target is raster again.
#[test]
fn read_pixels_sees_the_render_and_the_target_stays_raster() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    same(&read_fbo(t.fbo, T), &picture(2), "glReadPixels of the image's render");
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back");
    same(&t.storage(), &picture(2), "the storage is current");
    /* a reader every frame would trade the store for an untile every frame */
    t.render(&g, 3);
    same(&g.sample(&t), &picture(3), "the next sample");
    t.render(&g, 4);
    same(&read_fbo(t.fbo, T), &picture(4), "the next read");
    assert_eq!((last_store().address, last_store().memory_format), (t.base, 0), "stored raster");
    assert_eq!(table71::tiled_targets(), (1, 1), "no second image and no second write-back");
}

/// A second render into the image is what the next draw samples, and a
/// render of half of it loads the other half from the image.
#[test]
fn a_second_and_a_half_render_stay_in_the_image() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    let image = t.home().unwrap();
    same(&g.sample(&t), &picture(2), "the render into the image");
    t.render(&g, 3);
    same(&g.sample(&t), &picture(3), "the second render");
    t.render_half(&g, 4);
    let got = g.sample(&t);
    let half = jobs().into_iter().rev().find(|j| j.painted).unwrap();
    assert_eq!(half.loads, half.stores, "the half render loads the image it stores: {half:x?}");
    assert!(in_copy(&half.loads[0], &image), "{half:x?}");
    let want: Vec<u8> =
        (0..T).flat_map(|y| (0..T).flat_map(move |x| texel(if x < T / 2 { 4 } else { 3 }, x, y))).collect();
    same(&got, &want, "the left half is new, the right half was loaded");
    assert_eq!(t.copies(), [image], "the one image through it all");
    assert_eq!(table71::tiled_targets(), (1, 0));
    same(&read_fbo(t.fbo, T), &want, "and glReadPixels reads the same");
}

/// glCopyTexImage2D and glCopyTexSubImage2D read the framebuffer's level.
#[test]
fn copy_tex_image_reads_the_render() {
    for sub in [false, true] {
        let g = Gl::new();
        let t = Target::at_home(&g, false);
        // SAFETY: the context is current.
        let dst = unsafe {
            let (dst, _) = texture(T, false);
            glBindFramebuffer(GL_FRAMEBUFFER, t.fbo);
            let s = T as GLsizei;
            if sub {
                glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, s, s);
            } else {
                glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, s, s, 0);
            }
            no_errors("glCopyTex*");
            dst
        };
        assert_eq!(table71::tiled_targets(), (1, 1), "sub {sub}: level 0 was written back");
        // SAFETY: as above.
        let fbo = unsafe { fbo_of(dst, 0) };
        same(&read_fbo(fbo, T), &picture(2), &format!("sub {sub}: the copy holds the render"));
    }
}

/// A partial glTexSubImage2D keeps the texels around its box.
#[test]
fn a_partial_upload_keeps_the_render_around_it() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    let patch = [0xa5u8, 0x5a, 0xc3, 0xff].repeat(16 * 16);
    // SAFETY: the context is current; `patch` holds 16 rows of 16 texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        let p = patch.as_ptr() as *const c_void;
        glTexSubImage2D(GL_TEXTURE_2D, 0, 8, 24, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    no_errors("glTexSubImage2D");
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back before the write");
    let want: Vec<u8> = (0..T)
        .flat_map(|y| {
            (0..T).flat_map(move |x| {
                if (8..24).contains(&x) && (24..40).contains(&y) {
                    [0xa5, 0x5a, 0xc3, 0xff]
                } else {
                    texel(2, x, y)
                }
            })
        })
        .collect();
    same(&g.sample(&t), &want, "the draw samples the render with the patch");
    same(&read_fbo(t.fbo, T), &want, "and glReadPixels reads it");
}

/// glBlitFramebuffer reads the source's level.
#[test]
fn a_blit_reads_the_render() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    // SAFETY: the context is current.
    let fbo = unsafe {
        let (dst, _) = texture(T, false);
        let fbo = fbo_of(dst, 0);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, t.fbo);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fbo);
        let s = T as GLint;
        glBlitFramebuffer(0, 0, s, s, 0, 0, s, s, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        no_errors("glBlitFramebuffer");
        fbo
    };
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back");
    same(&read_fbo(fbo, T), &picture(2), "the blit's destination holds the render");
}

/// glGenerateMipmap the TFU refuses is the GL core's CPU filter, which reads
/// level 0.
#[test]
fn a_cpu_filtered_mipmap_reads_the_render() {
    let g = Gl::new();
    let t = Target::at_home(&g, true);
    set_tfu_rc(-5);
    t.generate();
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back for the filter");
    // SAFETY: the context is current.
    let level1 = unsafe { fbo_of(t.tex, 1) };
    same(&read_fbo(level1, T / 2), &picture_level1(2), "level 1 is filtered from the render");
    same(&read_fbo(t.fbo, T), &picture(2), "level 0 is the render");
}

/// A render into level 1 of the texture: the image's chain is no longer the
/// texture's, so the image goes back and the next draw samples a copy of
/// the storage.
#[test]
fn a_render_into_level_1_is_sampled() {
    let g = Gl::new();
    let t = Target::at_home(&g, true);
    t.generate();
    // SAFETY: the context is current.
    let level1 = unsafe { fbo_of(t.tex, 1) };
    Target::paint_into(&g, level1, T / 2, Paint { phase: 5, half: false });
    assert_eq!(table71::tiled_targets(), (1, 1), "the image went back before the render");
    same(&t.storage(), &picture(2), "level 0 is in the storage");
    same(&g.sample_level(&t, 1), &picture_of(5, T / 2, T / 2), "level 1 is the render into it");
    same(&g.sample_level(&t, 0), &picture(2), "level 0 is the render before");
}

/// Transform feedback whose vertex shader fetches the texture on the CPU.
#[test]
fn transform_feedback_fetches_the_render() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    let mut got = [0f32; 4];
    // SAFETY: the context is current; the buffer holds one vec4.
    unsafe {
        let prog = program(VS_FETCH, FS_NONE, &[c"v_texel"]);
        glFlush();
        set_paint(None);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glUseProgram(prog);
        glBindTexture(GL_TEXTURE_2D, t.tex);
        let mut buf: GLuint = 0;
        glGenBuffers(1, &mut buf);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, buf);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, core::ptr::null(), GL_STATIC_READ);
        glEnable(GL_RASTERIZER_DISCARD);
        glBeginTransformFeedback(GL_POINTS);
        glDrawArrays(GL_POINTS, 0, 1);
        glEndTransformFeedback();
        glDisable(GL_RASTERIZER_DISCARD);
        no_errors("the transform feedback draw");
        let p = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 16, GL_MAP_READ_BIT) as *const f32;
        assert!(!p.is_null(), "{:?}", log_lines());
        core::ptr::copy_nonoverlapping(p, got.as_mut_ptr(), 4);
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
    }
    let want = texel(2, 5, 9).map(|c| f32::from(c) / 255.0);
    assert_eq!(got, want, "the vertex shader fetched the render");
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back");
}

/// eglCreateImage: the siblings share the storage, so it holds the render
/// and the image is gone; later renders store the storage itself.
#[test]
fn an_egl_image_shares_the_render() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    // SAFETY: live handles; a texture's client buffer is its name.
    let image = unsafe {
        let buffer = t.tex as usize as EGLClientBuffer;
        eglCreateImageKHR(g.dpy, g.ctx, EGL_GL_TEXTURE_2D as EGLenum, buffer, core::ptr::null())
    };
    assert!(!image.is_null(), "eglCreateImageKHR: {:?}", log_lines());
    assert_eq!(table71::tiled_targets(), (1, 1), "level 0 was written back");
    same(&t.storage(), &picture(2), "the shared storage holds the render");
    assert!(t.copies().iter().all(|c| c.dead), "no copy stands for the storage: {:?}", t.copies());
    t.render(&g, 3);
    same(&read_fbo(t.fbo, T), &picture(3), "a later render");
    assert_eq!((last_store().address, last_store().memory_format), (t.base, 0), "is stored raster");
    assert_eq!(table71::tiled_targets(), (1, 1));
}

/* ---- the table's own rules ------------------------------------------------------------ */

/// New storage for the texture drops the image with no write-back.
#[test]
fn new_storage_drops_the_image() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    let before = t.storage();
    // SAFETY: the context is current.
    let (fbo, base) = unsafe {
        glFinish();
        let known = live_allocs();
        glBindTexture(GL_TEXTURE_2D, t.tex);
        let (s, none) = ((T * 2) as GLsizei, core::ptr::null());
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, none);
        glFinish();
        let new: Vec<_> = live_allocs().into_iter().filter(|a| !known.contains(a)).collect();
        assert_eq!(new.len(), 1, "the new storage: {new:?}");
        (fbo_of(t.tex, 0), new[0].0)
    };
    no_errors("glTexImage2D");
    assert_eq!(table71::tiled_targets(), (1, 0), "nothing was written back");
    assert_eq!(t.storage(), before, "the old storage is as it was");
    assert!(t.copies().is_empty(), "the image is freed: {:?}", t.copies());
    Target::paint_into(&g, fbo, T * 2, Paint { phase: 6, half: false });
    same(&read_fbo(fbo, T * 2), &picture_of(6, T * 2, T * 2), "a render into the new storage");
    assert_eq!((last_store().address, last_store().memory_format), (base, 0), "is stored raster");
}

/// One target more than the table keeps images for: the oldest image goes
/// back into its storage, after a flush and a wait, and every target still
/// reads what was rendered into it.
#[test]
fn the_oldest_image_is_written_back_for_one_more() {
    let g = Gl::new();
    let mut targets: Vec<Target> = Vec::new();
    for n in 0..=HOME_IMAGES {
        if n == HOME_IMAGES {
            assert_eq!(table71::tiled_targets(), (HOME_IMAGES as u32, 0));
            same(&targets[0].storage(), &picture(1), "the oldest target's storage is stale");
        }
        targets.push(Target::at_home(&g, false));
    }
    assert_eq!(table71::tiled_targets(), (HOME_IMAGES as u32 + 1, 1), "one image went back");
    assert!(targets[0].home().is_none(), "the oldest: {:?}", targets[0].copies());
    same(&targets[0].storage(), &picture(2), "its storage holds its render");
    assert!(targets[1..].iter().all(|t| t.home().is_some()), "the others keep their images");
    for (n, t) in targets.iter().enumerate() {
        same(&read_fbo(t.fbo, T), &picture(2), &format!("target {n}"));
    }
}

/// Two colour attachments: each is rendered into its own image.
#[test]
fn several_targets_each_have_their_image() {
    let g = Gl::new();
    let (a, b) = (Target::new(false), Target::new(false));
    let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: the context is current.
    let fbo = unsafe {
        let fbo = fbo_of(a.tex, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, b.tex, 0);
        glDrawBuffers(2, both.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        fbo
    };
    let render = |phase: u8| Target::paint_into(&g, fbo, T, Paint { phase, half: false });
    render(1);
    same(&g.sample(&a), &picture(1), "target 0, frame 1");
    same(&g.sample(&b), &picture(1 + 16), "target 1, frame 1");
    let copies = (a.copies(), b.copies());
    for frame in 2..=3u8 {
        render(frame);
        same(&g.sample(&a), &picture(frame), &format!("target 0, frame {frame}"));
        same(&g.sample(&b), &picture(frame + 16), &format!("target 1, frame {frame}"));
        let job = jobs().into_iter().rev().find(|j| j.painted).unwrap();
        let (ia, ib) = (a.home().expect("target 0's image"), b.home().expect("target 1's image"));
        assert!(in_copy(&job.stores[0], &ia) && in_copy(&job.stores[1], &ib), "{job:x?}");
        assert_eq!((a.copies().len(), b.copies().len()), (copies.0.len(), copies.1.len()), "no copy is made");
    }
    assert_eq!(table71::tiled_targets(), (2, 0));
    same(&read_fbo(a.fbo, T), &picture(3), "glReadPixels of target 0");
    same(&read_fbo(b.fbo, T), &picture(3 + 16), "glReadPixels of target 1");
}

/// A texture first sampled without a chain and then given one: the image of
/// one level goes back, and the chain's copy becomes the image.
#[test]
fn a_chain_asked_of_a_one_level_image_lays_it_out_again() {
    let g = Gl::new();
    let mut t = Target::at_home(&g, false);
    // SAFETY: the context is current.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
    }
    t.mips = true;
    t.generate();
    assert_eq!(table71::tiled_targets(), (1, 1), "the one-level image went back");
    same(&g.sample(&t), &picture(2), "the chain's copy holds the render");
    t.render(&g, 3);
    t.generate();
    same(&g.sample(&t), &picture(3), "and is the image of the next render");
    assert_eq!(table71::tiled_targets(), (2, 1));
    assert!(t.home().is_some_and(|c| c.chain), "{:?}", t.copies());
}

/// A draw that reads more levels than the image has: the image goes back
/// before the draw is staged, and the draw samples a copy of the storage.
#[test]
fn a_draw_reading_more_levels_than_the_image_has() {
    let g = Gl::new();
    // SAFETY: the context is current.
    let mut t = unsafe {
        let before = live_allocs();
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        /* the application's own chain, every level given */
        for level in 0..CHAIN {
            let (s, none) = ((T >> level) as GLsizei, core::ptr::null());
            glTexImage2D(GL_TEXTURE_2D, level as GLint, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, none);
        }
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        let new: Vec<_> = live_allocs().into_iter().filter(|a| !before.contains(a)).collect();
        assert_eq!(new.len(), 1, "the texture's storage: {new:?}");
        Target { tex, fbo: fbo_of(tex, 0), base: new[0].0, mips: false }
    };
    t.render(&g, 1);
    same(&g.sample(&t), &picture(1), "level 0 alone is sampled");
    t.render(&g, 2);
    assert!(t.home().is_some(), "an image of one level: {:?}", t.copies());
    // SAFETY: as above.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
    }
    t.mips = true;
    same(&g.sample(&t), &picture(2), "the chain's copy holds the render");
    assert_eq!(table71::tiled_targets(), (1, 1), "the one-level image went back");
    same(&t.storage(), &picture(2), "into the storage");
}

/// The texture record a draw sampling a `T`x`T` RGBA8 image of `CHAIN`
/// levels at `gpu` gets when the view ends at `max_level`: what texture71
/// composes, packed by v3d_tex71.c (tests/v3d71_table_tex_product.rs reads
/// a job's records the same way).
fn record_of(gpu: u32, max_level: u32) -> [u8; 24] {
    let t = texglue71::GlTexBind71 {
        max_level,
        ..texglue71::GlTexBind71::tex2d(texglue71::GLES_TEXFMT_RGBA8, T, T, CHAIN, gpu)
    };
    let s = texglue71::GlSampler71::filters(true, true, 2);
    let glued = texglue71::glue(&t, &s, 71, 10).unwrap();
    let f = texfill71::fill(&glued.tex, &glued.sampler).unwrap();
    let mut out = [0u8; 24];
    // SAFETY: a 24-byte output and a live struct.
    unsafe { assert!(v3d71_table_rig::v3d_tex71_pack_state(out.as_mut_ptr(), &f.state)) };
    out
}

/// Is `record` in the memory the last job was submitted with?
fn last_job_has(record: &[u8; 24]) -> bool {
    let ks = kicks();
    ks.last().expect("a job").mem().windows(record.len()).step_by(4).any(|w| w == record)
}

/// GL_TEXTURE_MAX_LEVEL below the image's chain: the record names the image
/// (its layout is the chain's) and the view still ends at the level GL says.
/// The GL core's clamp reaches the table only as the binding's level count.
#[test]
fn a_max_level_below_the_images_chain_ends_the_view() {
    let g = Gl::new();
    let t = Target::at_home(&g, true);
    t.generate();
    same(&g.sample(&t), &picture(2), "the whole chain is sampled in the image");
    let home = t.home().expect("the image");
    let (whole, clamped) = (record_of(home.gpu, CHAIN - 1), record_of(home.gpu, 1));
    assert_ne!(whole, clamped, "the record holds the view's last level");
    assert!(last_job_has(&whole), "the draw's record is the whole chain's");

    // SAFETY: the context is current.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 1);
    }
    same(&g.sample(&t), &picture(2), "the image is still what the draw samples");
    assert_eq!(t.home(), Some(home), "the same image: {:?}", t.copies());
    assert_eq!(table71::tiled_targets(), (1, 0), "nothing was written back for the shorter view");
    assert!(last_job_has(&clamped), "the view ends at level 1: {:?}", log_lines());
    assert!(!last_job_has(&whole), "no record of the draw reaches past level 1");
}

/// A CPU write of the storage after the copy was made: the copy no longer
/// holds what the storage holds, so the next render is not given it.
#[test]
fn an_upload_after_the_copy_keeps_the_next_render_raster() {
    let g = Gl::new();
    let t = Target::new(false);
    t.render(&g, 1);
    same(&g.sample(&t), &picture(1), "the copy");
    let patch = [0xa5u8, 0x5a, 0xc3, 0xff].repeat(8 * 8);
    // SAFETY: the context is current; `patch` holds 8 rows of 8 texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        let p = patch.as_ptr() as *const c_void;
        glTexSubImage2D(GL_TEXTURE_2D, 0, 48, 8, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    no_errors("glTexSubImage2D");
    /* the left half alone: the job loads the right half, with the patch */
    t.render_half(&g, 3);
    let want: Vec<u8> = (0..T)
        .flat_map(|y| {
            (0..T).flat_map(move |x| match (x, y) {
                (48..56, 8..16) => [0xa5, 0x5a, 0xc3, 0xff],
                (x, y) if x < T / 2 => texel(3, x, y),
                (x, y) => texel(1, x, y),
            })
        })
        .collect();
    same(&g.sample(&t), &want, "the render loaded the uploaded texels");
    let job = last_job();
    assert_eq!((job.loads[0].address, job.loads[0].memory_format), (t.base, 0), "{job:x?}");
    assert_eq!(table71::tiled_targets(), (0, 0));
}

/// A frame smaller than the attachment (a second, smaller colour
/// attachment): the Pi 5's store wrote past such a frame to the end of the
/// UIF block, so the render stays raster, a copy made before it is not
/// promoted after it, and an image is written back before it.
#[test]
fn a_frame_smaller_than_the_target_is_rendered_raster() {
    let g = Gl::new();
    let t = Target::new(false);
    // SAFETY: the context is current.
    let small = unsafe {
        let (tex, _) = texture(T / 2, false);
        let fbo = fbo_of(t.tex, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, tex, 0);
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        fbo
    };
    /* the picture of `whole` with the 32x32 corner of `corner` */
    let with_corner = |whole: u8, corner: u8| -> Vec<u8> {
        (0..T)
            .flat_map(|y| (0..T).flat_map(move |x| texel(if x < T / 2 && y < T / 2 { corner } else { whole }, x, y)))
            .collect()
    };
    t.render(&g, 1);
    same(&g.sample(&t), &picture(1), "the copy");
    Target::paint_into(&g, small, T / 2, Paint { phase: 7, half: false });
    /* a draw that paints nothing: the job stores what it loads */
    Target::draw_into(&g, t.fbo, T, None);
    same(&g.sample(&t), &with_corner(1, 7), "the copy made before the small frame is not the image");
    assert_eq!(table71::tiled_targets(), (0, 0));

    t.render(&g, 4);
    assert!(t.home().is_some(), "the copy made after it is: {:?}", t.copies());
    Target::paint_into(&g, small, T / 2, Paint { phase: 8, half: false });
    assert_eq!(table71::tiled_targets(), (1, 1), "the image went back before the small frame");
    // SAFETY: the context is current.
    unsafe { glFlush() };
    let job = last_job();
    assert_eq!((job.width, job.height), (T / 2, T / 2), "{job:x?}");
    assert_eq!((job.stores[0].address, job.stores[0].memory_format), (t.base, 0), "stored raster: {job:x?}");
    same(&g.sample(&t), &with_corner(4, 8), "the small frame's corner over the render");
}

/// glTexImage2D giving level 0 again at the same size, with texels: the
/// draw samples those, whether the GL core kept the storage or not.
#[test]
fn texels_given_again_at_the_same_size_are_sampled() {
    let g = Gl::new();
    let t = Target::at_home(&g, false);
    let texels = picture(9);
    // SAFETY: the context is current; `texels` holds T rows of T texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t.tex);
        let (s, p) = (T as GLsizei, texels.as_ptr() as *const c_void);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, s, s, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    no_errors("glTexImage2D");
    same(&g.sample(&t), &picture(9), "the draw samples the new texels");
    same(&read_fbo(t.fbo, T), &picture(9), "and glReadPixels reads them");
}

/// A draw that samples the texture it renders into (undefined in GL, but
/// the texture's later frames are not): the copy that draw made is older
/// than the draw, so the next render is not given it.
#[test]
fn a_draw_sampling_its_own_target_does_not_make_its_copy_the_image() {
    let g = Gl::new();
    let t = Target::new(false);
    t.render(&g, 1);
    // SAFETY: the context is current.
    unsafe {
        glFlush();
        set_paint(Some(Paint { phase: 2, half: false }));
        glUseProgram(g.sample);
        glBindTexture(GL_TEXTURE_2D, t.tex);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }
    no_errors("the draw sampling its own target");
    assert_eq!(t.copies().len(), 1, "that draw copied the first render: {:?}", t.copies());
    /* a draw that paints nothing: the job stores what it loads */
    Target::draw_into(&g, t.fbo, T, None);
    assert!(t.home().is_none(), "{:?}", t.copies());
    same(&g.sample(&t), &picture(2), "the second draw's picture, loaded from the storage");
    assert_eq!(table71::tiled_targets(), (0, 0));
}
