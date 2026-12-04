// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): the write mask and the clear of an R or RG
//! fixed-point or float colour image held in a four-channel store
//! (dEQP-GLES3 `fbo.render.shared_colorbuffer*.tex2d_{r8,rg8,rg16f}*` and
//! `fbo.color.blend.{r8,rg8,rg16f}_src_over`; docs/notes/v3d-fbo-render.md,
//! sections 6 and 7.1).
//!
//! The GL core keeps a `GL_R8` / `GL_RG8` image in the RGBA8 store and a
//! `GL_RG16F` one in the RGBA16F store, and the V3D's texture unit samples
//! that store as it is (`v3d/texture.rs` `tmu_format`, the XYZW row): the
//! green and blue a later `texture()` reads are what the store holds. The
//! back end sees the target as RGBA8888 / RGBA16F with no alpha, the same as
//! `GL_RGB8` / `GL_RGB16F`, so a draw wrote green and blue (the write mask was
//! RGB, `0b0111`) and a clear filled them with the clear colour's; a draw of
//! the texture on the window then showed them where ES 3.0 (4.3.2, 3.8.15)
//! gives 0. The fix: the GL core hands the V3D the format's channels
//! (`framebuffer::fb_target_color_channel_mask_n`, V3D only), a draw's
//! `GlesDraw::color_mask` and per-target masks are cut to them, which
//! `v3d::state::job_state` writes into COLOR_WRITE_MASKS, and a clear gives the
//! missing channels 0 (`draw::clear_channel_groups`, `apply_clear_plan`).
//!
//! Held:
//!
//! - a draw into an R8 / RG8 / RG16F texture or renderbuffer: the job's
//!   colour write mask is R / RG; the controls (RGB8, RGBA8, R16F on its own
//!   surface, RGBA16F) keep theirs;
//! - glClear of the same: the clear value the back end gets has green and blue
//!   0 (alpha is the alpha-width rule's, 1);
//! - an R8 texture beside an RGBA8 renderbuffer (two draw buffers): each RT
//!   has its own mask, R for the R8 one and RGBA for the other, and a glClear
//!   of both is split so the RGBA8 one keeps the application's colour.
//!
//! What it cannot see: the GPU. The back end here is a stand-in that records
//! each call and runs `v3d::state::job_state` on a draw; nothing is
//! rasterized or sampled, so no picture is a verdict here. Not verified on
//! hardware (HOST-ONLY).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fbo_render_pi4_v3d
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::state;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed by one call, and what the V3D made of it.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`' formats.
    formats: Vec<u8>,
    /// `GlesDraw::color_mask`.
    color_mask: u8,
    /// The job state's (colormask, rt_colormask_own, rt_colormask) of a
    /// draw the V3D takes.
    job: Option<(u32, bool, u32)>,
    /// `state::refusal` / `state::unsupported`, or the job builder's reason.
    refused: Option<&'static str>,
    /// A colour clear: (clear_target_mask, clear_rgba).
    clear: Option<(u8, [f32; 4])>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    let draws = d.index_count != 0;
    let refused = state::refusal(d).or_else(|| state::unsupported(d)).or_else(|| {
        if draws {
            state::job_state(d).err()
        } else {
            None
        }
    });
    let job = draws
        .then(|| state::job_state(d).ok())
        .flatten()
        .map(|st| (st.colormask, st.rt_colormask_own, st.rt_colormask));
    SEEN.lock().unwrap().push(Seen {
        draws,
        formats: d.targets[..n].iter().map(|t| t.format).collect(),
        color_mask: d.color_mask,
        job,
        refused,
        clear: d.do_clear.then_some((d.clear_target_mask, d.clear_rgba)),
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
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
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-fbo-render-pi4-v3d".as_ptr() as *const c_char,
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
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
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
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glColorMask(1, 1, 1, 1);
        glDisable(GL_BLEND);
        glDisable(GL_SCISSOR_TEST);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/* ---- the formats ----------------------------------------------------------- */

/// A colour format of the `fbo.render` cases, and the channels a draw into it
/// writes: `own` is `GlesDraw::color_mask` with every channel on, `job` the
/// V3D's COLOR_WRITE_MASKS for RT 0 (alpha out where the format has none),
/// `clear` what a glClear to (0.25, 0.5, 0.75, 1) gives the back end.
#[derive(Clone, Copy)]
struct Row {
    name: &'static str,
    ifmt: GLenum,
    own: u8,
    job: u32,
    clear: [f32; 4],
}

const CLEAR: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

const ROWS: [Row; 7] = [
    /* the three the fix is for: green and blue are not the format's */
    Row { name: "R8", ifmt: GL_R8, own: 0x9, job: 0x1, clear: [0.25, 0.0, 0.0, 1.0] },
    Row { name: "RG8", ifmt: GL_RG8, own: 0xb, job: 0x3, clear: [0.25, 0.5, 0.0, 1.0] },
    Row { name: "RG16F", ifmt: GL_RG16F, own: 0xb, job: 0x3, clear: [0.25, 0.5, 0.0, 1.0] },
    /* controls: alpha is the only channel missing, or none is, or the
     * format has a surface of its own */
    Row { name: "RGB8", ifmt: GL_RGB8, own: 0xf, job: 0x7, clear: CLEAR },
    Row { name: "RGBA8", ifmt: GL_RGBA8, own: 0xf, job: 0xf, clear: CLEAR },
    Row { name: "RGBA16F", ifmt: GL_RGBA16F, own: 0xf, job: 0xf, clear: CLEAR },
    Row { name: "R16F", ifmt: GL_R16F, own: 0xf, job: 0x7, clear: CLEAR },
];

/* ---- attachments, a program, a draw, a clear ------------------------------ */

#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture2d,
    Renderbuffer,
}

/// A bound framebuffer; dropped, it unbinds and deletes what it made.
struct Fbo {
    fb: GLuint,
    tex: Vec<GLuint>,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(self.tex.len() as GLsizei, self.tex.as_ptr());
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

fn fbo() -> Fbo {
    let mut fb = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    Fbo { fb, tex: vec![], rbs: vec![] }
}

/// Attach an 8x8 image of `ifmt` at GL_COLOR_ATTACHMENT0 + `at`.
fn attach(f: &mut Fbo, ifmt: GLenum, kind: Kind, at: GLenum) {
    let mut name = 0;
    // SAFETY: room for one name.
    unsafe {
        match kind {
            Kind::Texture2d => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexStorage2D(GL_TEXTURE_2D, 1, ifmt, 8, 8);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + at, GL_TEXTURE_2D, name, 0);
                f.tex.push(name);
            }
            Kind::Renderbuffer => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glRenderbufferStorage(GL_RENDERBUFFER, ifmt, 8, 8);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + at, GL_RENDERBUFFER, name);
                f.rbs.push(name);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{ifmt:#x} {kind:?}: storage and attach");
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

/// `outputs` plain `vec4` outputs writing every channel (the
/// `shared_colorbuffer` cases' flat colour), made current.
fn program(outputs: usize) {
    let decl: String =
        (0..outputs).map(|k| format!("layout(location = {k}) out mediump vec4 o{k};\n")).collect::<Vec<_>>().concat();
    let body: String = (0..outputs).map(|k| format!("o{k} = vec4(0.2, 0.4, 0.6, 0.8); ")).collect();
    let fs = format!("#version 300 es\n{decl}void main() {{ {body}}}\n");
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, &fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

/// Draw one triangle; the last draw the back end was handed and the GL error.
fn draw() -> (Option<Seen>, GLenum) {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    let e = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (s.into_iter().rev().find(|s| s.draws), e)
}

/// glClear of the colour buffers to [`CLEAR`]; the colour clears the back end
/// was handed, in order, and the GL error.
fn clear() -> (Vec<Seen>, GLenum) {
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(CLEAR[0], CLEAR[1], CLEAR[2], CLEAR[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    let e = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (s.into_iter().filter(|s| s.clear.is_some()).collect(), e)
}

/* ---- the tests -------------------------------------------------------------- */

/// A draw that writes every channel into an R8 / RG8 / RG16F texture or
/// renderbuffer writes only the format's colour channels: the GL core's
/// colour mask is R(G) plus alpha, and the V3D's COLOR_WRITE_MASKS is R(G)
/// (alpha out, the format has none). Before the fix both were RGB(A) and
/// `0b0111`, which left the sampled texture's green and blue the draw's.
#[test]
fn a_draw_into_an_r_or_rg_image_writes_only_its_channels() {
    let _g = context();
    for r in ROWS {
        for kind in [Kind::Texture2d, Kind::Renderbuffer] {
            let mut f = fbo();
            attach(&mut f, r.ifmt, kind, 0);
            assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{} {kind:?}", r.name);
            program(1);
            let (seen, e) = draw();
            assert_eq!(e, GL_NO_ERROR, "{} {kind:?}: the draw", r.name);
            let s = seen.unwrap_or_else(|| panic!("{} {kind:?}: the back end saw no draw", r.name));
            assert_eq!(s.refused, None, "{} {kind:?}", r.name);
            assert_eq!(s.color_mask, r.own, "{} {kind:?}: GlesDraw::color_mask", r.name);
            let (colormask, own, _) = s.job.unwrap_or_else(|| panic!("{} {kind:?}: no job state", r.name));
            assert_eq!((colormask, own), (r.job, false), "{} {kind:?}: COLOR_WRITE_MASKS of RT 0", r.name);
        }
    }
}

/// glColorMask still applies on top: green off on an RG8 texture is R.
#[test]
fn the_application_colour_mask_is_cut_to_the_format_not_widened() {
    let _g = context();
    let mut f = fbo();
    attach(&mut f, GL_RG8, Kind::Texture2d, 0);
    program(1);
    // SAFETY: plain GL call.
    unsafe { glColorMask(1, 0, 1, 1) };
    let (seen, e) = draw();
    assert_eq!(e, GL_NO_ERROR);
    let s = seen.expect("the back end saw no draw");
    assert_eq!((s.color_mask, s.job.map(|j| j.0)), (0x9, Some(0x1)));
}

/// glClear of an R8 / RG8 / RG16F image gives the back end the clear colour
/// with green and blue 0 where the format lacks them (ES 3.0 4.3.2): the TLB
/// clear writes all four channels of the store, which the texture is later
/// sampled from. Before the fix the value was the application's
/// (0.25, 0.5, 0.75, 1).
#[test]
fn a_clear_of_an_r_or_rg_image_stores_zero_in_the_channels_it_lacks() {
    let _g = context();
    for r in ROWS {
        for kind in [Kind::Texture2d, Kind::Renderbuffer] {
            let mut f = fbo();
            attach(&mut f, r.ifmt, kind, 0);
            let (clears, e) = clear();
            assert_eq!(e, GL_NO_ERROR, "{} {kind:?}: the clear", r.name);
            assert_eq!(clears.len(), 1, "{} {kind:?}: one clear pass", r.name);
            let (_, rgba) = clears[0].clear.unwrap();
            assert_eq!(rgba, r.clear, "{} {kind:?}: the clear value", r.name);
        }
    }
}

/// An R8 texture beside an RGBA8 renderbuffer, both draw buffers: each RT
/// gets its own mask (RT 0 R, RT 1 RGBA), and a glClear of both is two
/// passes, the RGBA8 one keeping the application's colour.
#[test]
fn an_r8_texture_beside_an_rgba8_renderbuffer_keeps_a_mask_and_a_clear_value_each() {
    let _g = context();
    let mut f = fbo();
    attach(&mut f, GL_R8, Kind::Texture2d, 0);
    attach(&mut f, GL_RGBA8, Kind::Renderbuffer, 1);
    let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
    // SAFETY: two draw buffers listed.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    program(2);
    let (seen, e) = draw();
    assert_eq!(e, GL_NO_ERROR, "the draw");
    let s = seen.expect("the back end saw no draw");
    assert_eq!(s.refused, None);
    assert_eq!(s.formats, [GLES_SURF_RGBA8888, GLES_SURF_RGBA8888]);
    let (colormask, own, rt) = s.job.expect("no job state");
    assert_eq!(colormask, 0x1, "RT 0, the R8 texture");
    assert!(own, "a mask per RT");
    assert_eq!(rt & 0xf, 0xf, "RT 1, the RGBA8 renderbuffer");

    let (clears, e) = clear();
    assert_eq!(e, GL_NO_ERROR, "the clear");
    let mut by_target: Vec<(u8, [f32; 4])> = clears.iter().map(|s| s.clear.unwrap()).collect();
    by_target.sort_by_key(|c| c.0);
    assert_eq!(by_target, [(0b01, [0.25, 0.0, 0.0, 1.0]), (0b10, CLEAR)], "one pass per channel set");
}
