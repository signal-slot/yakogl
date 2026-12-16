// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample resolve blit, per renderbuffer format, on the host
//! (docs/notes/es3-msaa-renderbuffers.md (b); ES 3.0.6 section 4.3.3).
//!
//! The stand-in back end of tests/es3_msaa_gl.rs with `max_samples` 4: its
//! `finish` writes the resolved colour into the memory of every 4x target
//! drawn, so a resolve blit that did not wait for the job copies zeros.
//! For every colour format `msaa::multisample_renderable` accepts (the float
//! ones need GL_EXT_color_buffer_float and are skipped), a 4x renderbuffer
//! framebuffer is drawn and resolved into a 1x one; the depth/stencil
//! formats resolve through the back end's plane entries with GL_NEAREST. The
//! ES 3.0 errors are checked per format: a format mismatch, a scaled or
//! moved or flipped resolve, GL_LINEAR on depth/stencil, and a sub-rectangle
//! that leaves the other destination pixels alone. Mesa 26.2.1
//! src/mesa/main/blit.c (`compatible_resolve_formats`) is the reference for
//! the format rule (sRGB folded into linear).
//!
//! The second half of the file (`sample queries per format`) pins the sample
//! queries and refusals for every format of ES 3.0 table 3.13: the counts
//! `glGetInternalformativ` lists (6.1.15), the integer-format refusal and the
//! error classes of `glRenderbufferStorageMultisample` (4.4.2.1), with the
//! capability on (`max_samples` 4) and off (0). Feature set of the whole
//! file: `host-test,gpu-v3d,shaderc-online,no-shader-table`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_formats
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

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

/// What the back end was handed by one draw.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `GlesDraw::samples`.
    samples: u8,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The 4x targets drawn since the last `finish`: (`target_gpu`, w, h).
static PENDING: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());

/// The colour the stand-in's job-end resolve leaves in an RGBA8 target.
const RESOLVED: [u8; 4] = [0x40, 0x80, 0xc0, 0xff];

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen { draws: d.index_count != 0, samples: d.samples });
    if d.samples > 1 {
        PENDING.lock().unwrap().push((d.target_gpu, d.target_w, d.target_h));
    }
    0
}

/// Note (b)7 in the stand-in: when the jobs are complete, `rb.mem` of every
/// 4x renderbuffer drawn holds the resolved colour, and not before (a copy
/// that did not wait reads the zeros the storage was made with).
unsafe extern "C" fn b_finish_resolve() -> i32 {
    for (gpu, w, h) in core::mem::take(&mut *PENDING.lock().unwrap()) {
        /* the stand-in OSAL's gpu address is the CPU pointer; RGBA8 rows of w*4 */
        let px = core::slice::from_raw_parts_mut(gpu as *mut [u8; 4], (w * h) as usize);
        px.fill(RESOLVED);
    }
    0
}

/// What `depth_resolve` / `stencil_resolve` were asked for: (id, w, h).
static DS_READS: Mutex<Vec<(u32, u32, u32)>> = Mutex::new(Vec::new());
/// One `ds_write`: (id, plane, x, y, w, h, the first element as bits).
type DsWrite = (u32, u32, u32, u32, u32, u32, u32);
/// What `ds_write` was handed.
static DS_WRITES: Mutex<Vec<DsWrite>> = Mutex::new(Vec::new());

/// The depth the stand-in keeps for every object: one sample a pixel (note (b)8).
const DEPTH: f32 = 0.375;
const STENCIL: u8 = 0x5a;

unsafe extern "C" fn b_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    DS_READS.lock().unwrap().push((id, w, h));
    core::slice::from_raw_parts_mut(dst, (pitch * h) as usize).fill(DEPTH);
    0
}
unsafe extern "C" fn b_stencil_resolve(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32 {
    DS_READS.lock().unwrap().push((id, w, h));
    core::slice::from_raw_parts_mut(dst, (pitch * h) as usize).fill(STENCIL);
    0
}
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn b_ds_write(
    id: u32,
    plane: u32,
    src: *const c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    _pitch: u32,
) -> i32 {
    let first =
        if plane == backend::DS_PLANE_STENCIL { *(src as *const u8) as u32 } else { (*(src as *const f32)).to_bits() };
    DS_WRITES.lock().unwrap().push((id, plane, x, y, w, h, first));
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
    name: c"es3-msaa-gl-formats".as_ptr() as *const c_char,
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
    max_index_size: 0,
};

/// [`BACKEND`] with the multisample capability on: it keeps 4 samples.
static BACKEND_MS4: YakoglBackend = YakoglBackend { max_samples: 4, finish: Some(b_finish_resolve), ..BACKEND };

/// [`BACKEND_MS4`] that also keeps depth/stencil planes per object and reads
/// them back one sample a pixel (note (b)8).
static BACKEND_MS4_DS: YakoglBackend = YakoglBackend {
    depth_resolve: Some(b_depth_resolve),
    stencil_resolve: Some(b_stencil_resolve),
    ds_write: Some(b_ds_write),
    ..BACKEND_MS4
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context with the stand-in back end of today: no multisample capability.
fn context() -> MutexGuard<'static, ()> {
    context_on(&BACKEND)
}

/// The context with `table` as the back end (a test that swapped in the 4x
/// one does not leak it into the next).
fn context_on(table: &'static YakoglBackend) -> MutexGuard<'static, ()> {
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
    // SAFETY: a static table; the lock above serialises the tests. Plain GL calls.
    unsafe {
        backend::g_backend = table;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    PENDING.lock().unwrap().clear();
    DS_READS.lock().unwrap().clear();
    DS_WRITES.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

/// The context with a stand-in back end that says `max_samples` 4.
fn context_ms4() -> MutexGuard<'static, ()> {
    context_on(&BACKEND_MS4)
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn geti(pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// glGetInternalformativ(GL_RENDERBUFFER, format, pname) with room for `n`
/// values: the values written (-777 marks one not written) and the error.
fn internalformat(format: GLenum, pname: GLenum, n: usize) -> (Vec<GLint>, GLenum) {
    let mut v = vec![-777; n];
    // SAFETY: room for `n` GLints.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, n as GLsizei, v.as_mut_ptr()) };
    (v, err())
}

/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// `glRenderbufferStorageMultisample(.., samples, format, w, h)` on a fresh
/// renderbuffer: its error and the renderbuffer (left bound).
fn storage_sized(samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
    }
    (err(), rb)
}

fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    storage_sized(samples, format, 8, 8)
}

/// GL_RENDERBUFFER_SAMPLES of `rb`.
fn rb_samples(rb: GLuint) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: plain GL calls; one GLint out.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// A bound 8x8 framebuffer with a renderbuffer of `samples` on each of
/// `formats`' colour attachments. A storage error comes back as `Err(error)`.
fn framebuffer(samples: GLsizei, formats: &[GLenum]) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    for (i, f) in formats.iter().enumerate() {
        let (e, rb) = storage(samples, *f);
        fbo.rbs.push(rb);
        if e != GL_NO_ERROR {
            return Err(e);
        }
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_RENDERBUFFER, rb) };
    }
    assert_eq!(err(), GL_NO_ERROR);
    Ok(fbo)
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// A 2D RGBA8 texture of 8x8, left bound.
fn texture() -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls; one name out.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    assert_eq!(err(), GL_NO_ERROR);
    tex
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

/// The current program: one float output.
fn program() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    );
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

/// Draw one triangle over the bound framebuffer, the job left unfinished.
fn draw_unfinished() {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/// Draw one triangle and hand back what the back end was given for it.
fn draw() -> Seen {
    SEEN.lock().unwrap().clear();
    draw_unfinished();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// glBlitFramebuffer of colour from `read` to `draw_fb` over the given
/// rectangles; the GL error.
fn blit(read: GLuint, draw_fb: GLuint, src: [GLint; 4], dst: [GLint; 4]) -> GLenum {
    blit_with(read, draw_fb, src, dst, GL_COLOR_BUFFER_BIT, GL_NEAREST)
}

/// glBlitFramebuffer from `read` to `draw_fb` with any mask and filter; the
/// GL error.
fn blit_with(
    read: GLuint,
    draw_fb: GLuint,
    src: [GLint; 4],
    dst: [GLint; 4],
    mask: GLbitfield,
    filter: GLenum,
) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(src[0], src[1], src[2], src[3], dst[0], dst[1], dst[2], dst[3], mask, filter);
    }
    err()
}

/// The 8x8 RGBA8 pixels of colour attachment 0 of single-sample `fb`, row
/// by row from the bottom.
fn pixels(fb: GLuint) -> Vec<[u8; 4]> {
    let mut px = vec![[0x11u8; 4]; 64];
    // SAFETY: room for 8x8 RGBA/UNSIGNED_BYTE pixels (rows of 32 bytes).
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px
}

/// A 4x RGBA8 framebuffer drawn into, its job submitted but not finished.
fn drawn_4x() -> Fbo {
    let src = framebuffer(4, &[GL_RGBA8]).unwrap();
    program();
    draw_unfinished();
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(PENDING.lock().unwrap().len(), 1, "the 4x draw's job is pending");
    src
}

/// Is pixel (x, y) of an 8x8 image inside rectangle `r` (x0, y0, x1, y1)?
fn inside(i: usize, r: [GLint; 4]) -> bool {
    let (x, y) = ((i % 8) as GLint, (i / 8) as GLint);
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

const FULL: [GLint; 4] = [0, 0, 8, 8];

/* ---- per format ----------------------------------------------------------- */

/// The colour formats a 4x renderbuffer can have and the resolve rule covers.
const COLOUR: [(GLenum, &str); 9] = [
    (GL_R8, "R8"),
    (GL_RG8, "RG8"),
    (GL_RGB8, "RGB8"),
    (GL_RGBA8, "RGBA8"),
    (GL_RGB565, "RGB565"),
    (GL_RGBA4, "RGBA4"),
    (GL_RGB5_A1, "RGB5_A1"),
    (GL_RGB10_A2, "RGB10_A2"),
    (GL_SRGB8_ALPHA8, "SRGB8_ALPHA8"),
];

/// What a zero-filled, untouched image of `f` reads: 0, 0, 0, 0, alpha 255
/// where the format has no alpha (ES 3.0 4.3.2).
fn zeros(f: GLenum) -> [u8; 4] {
    if matches!(f, GL_R8 | GL_RG8 | GL_RGB8 | GL_RGB565) {
        [0, 0, 0, 255]
    } else {
        [0; 4]
    }
}

fn linear(f: GLenum) -> GLenum {
    if f == GL_SRGB8_ALPHA8 {
        GL_RGBA8
    } else {
        f
    }
}

/// A 4x framebuffer of `format` drawn into, its job submitted not finished.
fn drawn_ms(format: GLenum) -> Fbo {
    let src = framebuffer(4, &[format]).unwrap();
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{format:#x}");
    program();
    draw_unfinished();
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(PENDING.lock().unwrap().len(), 1, "the 4x draw's job is pending");
    src
}

/// Every colour-renderable format resolves a drawn 4x framebuffer into a 1x
/// one of the same format, after waiting for the job: the destination is not
/// the zeros it was made with (the storage is RGBA8888 for each of them, so
/// the exact bits are the stand-in's; only RGBA8 and SRGB8_ALPHA8 are pinned).
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: no ES 3.0 texture class is sampled yet (mali::backend::SAMPLED_TEXFMTS is 0), so this format is GL_INVALID_OPERATION"
)]
fn resolve_per_colour_format() {
    let _g = context_ms4();
    for (f, name) in COLOUR {
        let dst = framebuffer(0, &[f]).unwrap();
        let src = drawn_ms(f);
        assert_eq!(blit(src.fb, dst.fb, FULL, FULL), GL_NO_ERROR, "{name}");
        assert!(PENDING.lock().unwrap().is_empty(), "{name}: the blit waited for the 4x job");
        let px = pixels(dst.fb);
        assert!(px.iter().all(|p| *p == px[0]), "{name}: one colour");
        assert!(px[0] != zeros(f), "{name}: resolved, not zero: {:?}", px[0]);
        if matches!(f, GL_RGBA8 | GL_SRGB8_ALPHA8) {
            assert_eq!(px[0], RESOLVED, "{name}");
        }
    }
}

/// ES 3.0 4.3.3: the formats must match; Mesa folds sRGB into linear first
/// (`compatible_resolve_formats`). Every pair of colour formats is
/// GL_INVALID_OPERATION unless they differ only in sRGB.
#[test]
fn format_mismatch_per_pair() {
    let _g = context_ms4();
    for (sf, sname) in COLOUR {
        let src = framebuffer(4, &[sf]).unwrap();
        for (df, dname) in COLOUR {
            let dst = framebuffer(0, &[df]).unwrap();
            let want = if linear(sf) == linear(df) { GL_NO_ERROR } else { GL_INVALID_OPERATION };
            assert_eq!(blit(src.fb, dst.fb, FULL, FULL), want, "{sname} into {dname}");
        }
    }
}

/// The named cases: SRGB8_ALPHA8 into RGBA8 is allowed, RGBA8 into RGB565 is
/// not, and the filter error outranks it.
#[test]
fn format_mismatch_named_pairs() {
    let _g = context_ms4();
    let srgb = framebuffer(4, &[GL_SRGB8_ALPHA8]).unwrap();
    let rgba = framebuffer(0, &[GL_RGBA8]).unwrap();
    assert_eq!(blit(srgb.fb, rgba.fb, FULL, FULL), GL_NO_ERROR, "SRGB8_ALPHA8 to RGBA8");
    let rgba4x = framebuffer(4, &[GL_RGBA8]).unwrap();
    let r565 = framebuffer(0, &[GL_RGB565]).unwrap();
    assert_eq!(blit(rgba4x.fb, r565.fb, FULL, FULL), GL_INVALID_OPERATION, "RGBA8 to RGB565");
    let e = blit_with(rgba4x.fb, r565.fb, FULL, FULL, GL_COLOR_BUFFER_BIT, GL_RGBA);
    assert_eq!(e, GL_INVALID_ENUM, "the filter outranks it");
}

/// The rectangle rules hold on every format: a scaled, moved or flipped
/// resolve is GL_INVALID_OPERATION and copies nothing.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: no ES 3.0 texture class is sampled yet (mali::backend::SAMPLED_TEXFMTS is 0), so this format is GL_INVALID_OPERATION"
)]
fn rectangle_errors_per_colour_format() {
    let _g = context_ms4();
    for (f, name) in COLOUR {
        let dst = framebuffer(0, &[f]).unwrap();
        let src = drawn_ms(f);
        assert_eq!(blit(src.fb, dst.fb, FULL, [0, 0, 4, 4]), GL_INVALID_OPERATION, "{name} scaled down");
        assert_eq!(blit(src.fb, dst.fb, [0, 0, 4, 4], FULL), GL_INVALID_OPERATION, "{name} scaled up");
        assert_eq!(blit(src.fb, dst.fb, [0, 0, 4, 4], [4, 4, 8, 8]), GL_INVALID_OPERATION, "{name} moved");
        assert_eq!(blit(src.fb, dst.fb, FULL, [8, 0, 0, 8]), GL_INVALID_OPERATION, "{name} mirrored x");
        assert_eq!(blit(src.fb, dst.fb, FULL, [0, 8, 8, 0]), GL_INVALID_OPERATION, "{name} mirrored y");
        assert_eq!(PENDING.lock().unwrap().len(), 1, "{name}: a refused blit waits for nothing");
        PENDING.lock().unwrap().clear();
        assert!(pixels(dst.fb).iter().all(|p| *p == zeros(f)), "{name}: no copy");
    }
}

/// A sub-rectangle resolve of every format leaves the other pixels of the
/// destination as they were (the zeros it was made with).
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: no ES 3.0 texture class is sampled yet (mali::backend::SAMPLED_TEXFMTS is 0), so this format is GL_INVALID_OPERATION"
)]
fn sub_rectangle_per_colour_format() {
    let _g = context_ms4();
    let region = [2, 1, 6, 5];
    for (f, name) in COLOUR {
        let dst = framebuffer(0, &[f]).unwrap();
        let src = drawn_ms(f);
        assert_eq!(blit(src.fb, dst.fb, region, region), GL_NO_ERROR, "{name}");
        for (i, p) in pixels(dst.fb).iter().enumerate() {
            if inside(i, region) {
                assert!(*p != zeros(f), "{name}: pixel ({}, {}) resolved", i % 8, i / 8);
            } else {
                assert_eq!(*p, zeros(f), "{name}: pixel ({}, {}) untouched", i % 8, i / 8);
            }
        }
    }
}

/* ---- depth and stencil ---------------------------------------------------- */

const D: GLbitfield = GL_DEPTH_BUFFER_BIT;
const S: GLbitfield = GL_STENCIL_BUFFER_BIT;
const DEPTH_ATT: GLenum = GL_DEPTH_ATTACHMENT;
const DS_ATT: GLenum = GL_DEPTH_STENCIL_ATTACHMENT;

/// (format, attachment, mask bits, name)
const DS: [(GLenum, GLenum, GLbitfield, &str); 6] = [
    (GL_DEPTH_COMPONENT16, DEPTH_ATT, D, "DEPTH_COMPONENT16"),
    (GL_DEPTH_COMPONENT24, DEPTH_ATT, D, "DEPTH_COMPONENT24"),
    (GL_DEPTH_COMPONENT32F, DEPTH_ATT, D, "DEPTH_COMPONENT32F"),
    (GL_DEPTH24_STENCIL8, DS_ATT, D | S, "DEPTH24_STENCIL8"),
    (GL_DEPTH32F_STENCIL8, DS_ATT, D | S, "DEPTH32F_STENCIL8"),
    (GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, S, "STENCIL_INDEX8"),
];

/// An RGBA8 framebuffer of `samples` with a `format` depth/stencil renderbuffer.
fn with_ds(samples: GLsizei, format: GLenum, attachment: GLenum) -> Fbo {
    let mut fbo = framebuffer(samples, &[GL_RGBA8]).unwrap();
    let (e, rb) = storage(samples, format);
    assert_eq!(e, GL_NO_ERROR, "{format:#x} x{samples}");
    fbo.rbs.push(rb);
    // SAFETY: a renderbuffer this test made, on the bound framebuffer.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{format:#x} x{samples}");
    fbo
}

/// The `ds_write`s of pixels (a write of none is the "can it be written" probe).
fn writes() -> Vec<DsWrite> {
    DS_WRITES.lock().unwrap().iter().copied().filter(|w| w.4 * w.5 != 0).collect()
}

/// Each depth/stencil format resolves with GL_NEAREST, one sample a pixel
/// (note (b)8): the planes the mask names are written whole into the
/// destination's object, with the values the back end holds.
#[test]
fn depth_stencil_resolve_per_format() {
    let _g = context_on(&BACKEND_MS4_DS);
    for (f, att, mask, name) in DS {
        DS_READS.lock().unwrap().clear();
        DS_WRITES.lock().unwrap().clear();
        let src = with_ds(4, f, att);
        let dst = with_ds(0, f, att);
        assert_eq!(blit_with(src.fb, dst.fb, FULL, FULL, mask, GL_NEAREST), GL_NO_ERROR, "{name}");
        let w = writes();
        let mut planes: Vec<(u32, u32)> = w.iter().map(|w| (w.1, w.6)).collect();
        planes.sort();
        let mut want = Vec::new();
        if mask & D != 0 {
            want.push((backend::DS_PLANE_DEPTH, DEPTH.to_bits()));
        }
        if mask & S != 0 {
            want.push((backend::DS_PLANE_STENCIL, STENCIL as u32));
        }
        want.sort();
        assert_eq!(planes, want, "{name}: {w:?}");
        for x in &w {
            assert_eq!((x.2, x.3, x.4, x.5), (0, 0, 8, 8), "{name}: the whole plane");
        }
    }
}

/// GL_LINEAR on depth or stencil is GL_INVALID_OPERATION (4.3.3); a scaled,
/// moved or flipped depth/stencil resolve too. Nothing is written.
#[test]
fn depth_stencil_errors_per_format() {
    let _g = context_on(&BACKEND_MS4_DS);
    for (f, att, mask, name) in DS {
        let src = with_ds(4, f, att);
        let dst = with_ds(0, f, att);
        let b = |s, d, filter| blit_with(src.fb, dst.fb, s, d, mask, filter);
        assert_eq!(b(FULL, FULL, GL_LINEAR), GL_INVALID_OPERATION, "{name} LINEAR");
        assert_eq!(b(FULL, [0, 0, 4, 4], GL_NEAREST), GL_INVALID_OPERATION, "{name} scaled");
        assert_eq!(b([0, 0, 4, 4], [4, 4, 8, 8], GL_NEAREST), GL_INVALID_OPERATION, "{name} moved");
        assert_eq!(b(FULL, [0, 8, 8, 0], GL_NEAREST), GL_INVALID_OPERATION, "{name} flipped");
        assert!(writes().is_empty(), "{name}: no copy");
    }
}

/// The depth/stencil formats of the two sides must be identical (4.3.3): D16
/// into D24, D24 into D32F and D24S8 into D32FS8 are GL_INVALID_OPERATION.
#[test]
fn depth_stencil_format_mismatch() {
    let _g = context_on(&BACKEND_MS4_DS);
    let pairs = [
        (GL_DEPTH_COMPONENT16, DEPTH_ATT, GL_DEPTH_COMPONENT24, DEPTH_ATT, D),
        (GL_DEPTH_COMPONENT24, DEPTH_ATT, GL_DEPTH_COMPONENT32F, DEPTH_ATT, D),
        (GL_DEPTH24_STENCIL8, DS_ATT, GL_DEPTH32F_STENCIL8, DS_ATT, D | S),
    ];
    for (sf, sa, df, da, mask) in pairs {
        let src = with_ds(4, sf, sa);
        let dst = with_ds(0, df, da);
        let e = blit_with(src.fb, dst.fb, FULL, FULL, mask, GL_NEAREST);
        assert_eq!(e, GL_INVALID_OPERATION, "{sf:#x} into {df:#x}");
    }
}

/// A sub-rectangle depth/stencil resolve writes only that rectangle.
#[test]
fn depth_stencil_sub_rectangle() {
    let _g = context_on(&BACKEND_MS4_DS);
    let region = [2, 1, 6, 5];
    for (f, att, mask, name) in DS {
        DS_WRITES.lock().unwrap().clear();
        let src = with_ds(4, f, att);
        let dst = with_ds(0, f, att);
        assert_eq!(blit_with(src.fb, dst.fb, region, region, mask, GL_NEAREST), GL_NO_ERROR, "{name}");
        let w = writes();
        assert!(!w.is_empty(), "{name}: written");
        for x in &w {
            assert_eq!((x.2, x.3, x.4, x.5), (2, 1, 4, 4), "{name}: only the rectangle: {x:?}");
        }
    }
}

/* ---- sample queries per format (ES 3.0.6 6.1.15, 4.4.2.1) --------------- */

/// Table 3.13's colour-renderable formats that have multisample storage.
const Q_COLOUR: [GLenum; 9] =
    [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB8, GL_RGB565, GL_RGBA4, GL_RGB5_A1, GL_R8, GL_RG8];
/// Depth and stencil formats of table 3.13.
const Q_DS: [GLenum; 6] = [
    GL_DEPTH_COMPONENT16,
    GL_DEPTH_COMPONENT24,
    GL_DEPTH_COMPONENT32F,
    GL_DEPTH24_STENCIL8,
    GL_DEPTH32F_STENCIL8,
    GL_STENCIL_INDEX8,
];
/// Signed and unsigned integer colour formats: no multisample storage.
const Q_INT: [GLenum; 19] = [
    GL_R8I,
    GL_R8UI,
    GL_R16I,
    GL_R16UI,
    GL_R32I,
    GL_R32UI,
    GL_RG8I,
    GL_RG8UI,
    GL_RG16I,
    GL_RG16UI,
    GL_RG32I,
    GL_RG32UI,
    GL_RGBA8I,
    GL_RGBA8UI,
    GL_RGBA16I,
    GL_RGBA16UI,
    GL_RGBA32I,
    GL_RGBA32UI,
    GL_RGB10_A2UI,
];
/// Sized formats that are not colour-, depth- or stencil-renderable in ES 3.0
/// core (table 3.13 lacks the renderable mark): GL_INVALID_ENUM.
const Q_NOT_RENDERABLE: [GLenum; 8] =
    [GL_R8_SNORM, GL_RGBA8_SNORM, GL_RGB9_E5, GL_R11F_G11F_B10F, GL_RGB8_SNORM, GL_RGB8I, GL_RGB8UI, GL_RGB16UI];

/// The error of one `glRenderbufferStorageMultisample`; the renderbuffer is
/// deleted again (the context has few names and little memory to give out).
fn store_err(samples: GLsizei, format: GLenum) -> GLenum {
    let (e, rb) = storage(samples, format);
    // SAFETY: a renderbuffer this function made.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    e
}

fn q_counts(f: GLenum) -> Vec<GLint> {
    let (n, e) = internalformat(f, GL_NUM_SAMPLE_COUNTS, 1);
    assert_eq!(e, GL_NO_ERROR, "{f:#x}: NUM_SAMPLE_COUNTS");
    let n = n[0];
    assert!(n >= 0, "{f:#x}: count {n}");
    if n == 0 {
        return vec![];
    }
    let (v, e) = internalformat(f, GL_SAMPLES, n as usize);
    assert_eq!(e, GL_NO_ERROR, "{f:#x}: SAMPLES");
    v
}

/// (a) ES 3.0.6 6.1.15: the counts are listed in descending order, the
/// largest is GL_MAX_SAMPLES (4.4.2.1 / table 6.x), for every colour, depth
/// and stencil format.
#[test]
fn counts_descend_and_largest_is_max_samples() {
    let _g = context_ms4();
    let max = geti(GL_MAX_SAMPLES);
    assert_eq!(max, 4, "ES 3.0 requires MAX_SAMPLES >= 4");
    for f in Q_COLOUR.iter().chain(Q_DS.iter()) {
        let v = q_counts(*f);
        assert!(!v.is_empty(), "{f:#x}: no counts");
        assert!(v.windows(2).all(|w| w[0] > w[1]), "{f:#x}: not descending: {v:?}");
        assert_eq!(v[0], max, "{f:#x}: largest {v:?} != MAX_SAMPLES");
        assert!(v.iter().all(|c| *c >= 1), "{f:#x}: {v:?}");
    }
}

/// (b) ES 3.0.6 6.1.15: integer formats list no sample count; 4.4.2.1:
/// glRenderbufferStorageMultisample with samples > 0 on one is
/// GL_INVALID_OPERATION, samples 0 stores.
#[test]
fn integer_formats_refuse_samples() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        for f in Q_INT {
            assert!(q_counts(f).is_empty(), "{f:#x}: NUM_SAMPLE_COUNTS must be 0");
            let (v, e) = internalformat(f, GL_SAMPLES, 4);
            assert_eq!((e, v), (GL_NO_ERROR, vec![-777; 4]), "{f:#x}: SAMPLES writes none");
            for samples in [1, 2, 4] {
                assert_eq!(store_err(samples, f), GL_INVALID_OPERATION, "{f:#x} x{samples}");
            }
            let (e, rb) = storage(0, f);
            assert_eq!(e, GL_NO_ERROR, "{f:#x} x0");
            assert_eq!(rb_samples(rb), 0);
            // SAFETY: a renderbuffer this test made.
            unsafe { glDeleteRenderbuffers(1, &rb) };
        }
    }
}

/// (c) samples above GL_MAX_SAMPLES. ES 3.0.6 4.4.2.1 gives
/// GL_INVALID_OPERATION ("samples is greater than the maximum number of
/// samples supported for internalformat"); the 3.0.0 text said
/// GL_INVALID_VALUE, which 3.0.1 and later replaced (Mesa: INVALID_OPERATION
/// on ES 3). A negative count is GL_INVALID_VALUE.
#[test]
fn samples_past_max_samples() {
    let _g = context_ms4();
    let max = geti(GL_MAX_SAMPLES);
    for f in Q_COLOUR.iter().chain(Q_DS.iter()) {
        assert_eq!(store_err(max, *f), GL_NO_ERROR, "{f:#x} x{max}");
        for samples in [max + 1, 16, i32::MAX] {
            assert_eq!(store_err(samples, *f), GL_INVALID_OPERATION, "{f:#x} x{samples}");
        }
        assert_eq!(store_err(-1, *f), GL_INVALID_VALUE, "{f:#x} x-1");
    }
}

/// (d) 4.4.2.1: a target other than GL_RENDERBUFFER is GL_INVALID_ENUM, a
/// format that cannot be rendered to is GL_INVALID_ENUM, negative sizes are
/// GL_INVALID_VALUE, no renderbuffer bound is GL_INVALID_OPERATION; 6.1.15
/// gives GL_INVALID_ENUM for the same formats and targets.
#[test]
fn non_renderable_formats_and_bad_targets() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        for f in Q_NOT_RENDERABLE {
            for samples in [0, 1, 4] {
                assert_eq!(store_err(samples, f), GL_INVALID_ENUM, "{f:#x} x{samples}");
            }
            for pname in [GL_NUM_SAMPLE_COUNTS, GL_SAMPLES] {
                assert_eq!(internalformat(f, pname, 1).1, GL_INVALID_ENUM, "{f:#x} {pname:#x}");
            }
        }
        for f in [0, GL_RGBA, GL_DEPTH_COMPONENT, GL_LUMINANCE, 0xdead] {
            assert_eq!(store_err(0, f), GL_INVALID_ENUM, "{f:#x}");
        }
        let (_, rb) = storage(0, GL_RGBA8);
        // SAFETY: plain GL calls.
        unsafe {
            for t in [GL_FRAMEBUFFER, GL_TEXTURE_2D, GL_NONE, GL_RENDERBUFFER_SAMPLES] {
                glRenderbufferStorageMultisample(t, 0, GL_RGBA8, 4, 4);
                assert_eq!(err(), GL_INVALID_ENUM, "target {t:#x}");
            }
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, -1, 4);
            assert_eq!(err(), GL_INVALID_VALUE, "width");
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, 4, -1);
            assert_eq!(err(), GL_INVALID_VALUE, "height");
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, 4, 4);
            assert_eq!(err(), GL_INVALID_OPERATION, "no renderbuffer bound");
            glDeleteRenderbuffers(1, &rb);
        }
    }
}

/// (e) With the capability off GL_MAX_SAMPLES is 1: every format lists
/// either no count or the one count 1 (the largest equals MAX_SAMPLES),
/// integer formats list none, 1 sample stores and 2 or more are
/// GL_INVALID_OPERATION.
#[test]
fn capability_off_reports_what_max_samples_1_allows() {
    let _g = context();
    let max = geti(GL_MAX_SAMPLES);
    assert_eq!(max, 1);
    for f in Q_COLOUR.iter().chain(Q_DS.iter()) {
        let v = q_counts(*f);
        assert!(v.is_empty() || v == [max], "{f:#x}: {v:?}");
        assert!(v.windows(2).all(|w| w[0] > w[1]));
        assert_eq!(store_err(0, *f), GL_NO_ERROR, "{f:#x} x0");
        assert_eq!(store_err(1, *f), GL_NO_ERROR, "{f:#x} x1");
        for samples in [2, 4, 8] {
            assert_eq!(store_err(samples, *f), GL_INVALID_OPERATION, "{f:#x} x{samples}");
        }
    }
    for f in Q_INT {
        assert!(q_counts(f).is_empty(), "{f:#x}");
        assert_eq!(store_err(1, f), GL_INVALID_OPERATION, "{f:#x} x1");
    }
    for f in Q_NOT_RENDERABLE {
        assert_eq!(store_err(1, f), GL_INVALID_ENUM, "{f:#x}");
    }
}
