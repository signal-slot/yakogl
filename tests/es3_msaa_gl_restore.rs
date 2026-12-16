// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Re-storage of an attached renderbuffer between 4x and 1x, and what it does
//! to completeness, to the draws and to the resolve blit, on the 4x stand-in
//! (docs/notes/es3-msaa-renderbuffers.md (b)4, (b)5, (b)7).
//!
//! Helpers are copied from tests/es3_msaa_gl_draws.rs (tests/es3_msaa_gl.rs
//! says what the stand-in is). `GlesDraw::target_id` / `target_gen` are pinned
//! there and not asserted here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_restore
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![allow(dead_code)]
#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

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

/// `samples` of every application draw the back end received, in order.
static ALL: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// `(target_id, target_gen)` of every application draw, in order.
static IDS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The 4x targets drawn since the last `finish`: (`target_gpu`, w, h).
static PENDING: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());

/// The colour the stand-in's job-end resolve leaves in an RGBA8 target.
const RESOLVED: [u8; 4] = [0x40, 0x80, 0xc0, 0xff];

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen { draws: d.index_count != 0, samples: d.samples });
    if d.index_count != 0 {
        ALL.lock().unwrap().push(d.samples);
        IDS.lock().unwrap().push((d.target_id, d.target_gen));
        assert_eq!((d.target_ids[0], d.target_gens[0]), (d.target_id, d.target_gen), "slot 0 mirrors the scalar pair");
    }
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
    name: c"es3-msaa-gl".as_ptr() as *const c_char,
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
    ALL.lock().unwrap().clear();
    IDS.lock().unwrap().clear();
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
    /* a new object draws to attachment 0 alone (ES 3.0 4.2.1): every colour
     * attachment made here is named a draw buffer */
    if formats.len() > 1 {
        let bufs: Vec<GLenum> = (0..formats.len() as GLenum).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        // SAFETY: `bufs.len()` readable enums.
        unsafe { glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr()) };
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

/// Specify `rb` again with `samples`, `format` and a size.
fn restore_sized(rb: GLuint, samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) {
    // SAFETY: plain GL calls on a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

fn restore(rb: GLuint, samples: GLsizei, format: GLenum) {
    restore_sized(rb, samples, format, 8, 8);
}

/// Bind `fb` and try one draw: the samples the back end got, or None when
/// the draw was refused as GL_INVALID_FRAMEBUFFER_OPERATION (and then the
/// back end saw nothing).
fn try_draw(fb: GLuint) -> Option<u8> {
    // a dropped Fbo unsets the program
    program();
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    ALL.lock().unwrap().clear();
    draw_unfinished();
    let e = err();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let all = core::mem::take(&mut *ALL.lock().unwrap());
    if e == GL_INVALID_FRAMEBUFFER_OPERATION {
        assert!(all.is_empty(), "a refused draw reaches the back end");
        return None;
    }
    assert_eq!(e, GL_NO_ERROR);
    assert_eq!(all.len(), 1);
    Some(all[0])
}

/// A fresh 1x destination.
fn dst_1x() -> Fbo {
    framebuffer(0, &[GL_RGBA8]).unwrap()
}

/// The observable state of `src` after a re-storage: (GL_RENDERBUFFER_SAMPLES
/// of its renderbuffer, completeness, samples of the next draw, the error of
/// a full resolve blit into a fresh 1x RGBA8 destination, that destination's
/// pixels).
fn observe(src: &Fbo) -> (GLint, GLenum, Option<u8>, GLenum, Vec<[u8; 4]>) {
    let rb = rb_samples(src.rbs[0]);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, src.fb) };
    let st = status();
    let drawn = try_draw(src.fb);
    let dst = dst_1x();
    let e = blit(src.fb, dst.fb, FULL, FULL);
    let px = pixels(dst.fb);
    (rb, st, drawn, e, px)
}

const OFF: [[u8; 4]; 64] = [[0; 4]; 64];

/// Re-storing 4x -> 1x -> 4x: after each step the renderbuffer reports its
/// samples, the FBO stays complete, the next draw has the matching count and
/// the blit is accepted; only the 4x steps carry the resolved colour.
#[test]
fn four_one_four() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    let (rb, st, d, e, px) = observe(&fbo);
    assert_eq!((rb, st, d, e), (4, GL_FRAMEBUFFER_COMPLETE, Some(4), GL_NO_ERROR), "4x");
    assert!(px.iter().all(|p| *p == RESOLVED), "4x resolves");

    restore(fbo.rbs[0], 0, GL_RGBA8);
    let (rb, st, d, e, px) = observe(&fbo);
    assert_eq!((rb, st, d, e), (0, GL_FRAMEBUFFER_COMPLETE, Some(1), GL_NO_ERROR), "1x");
    assert_eq!(px, OFF, "a 1x source is copied as is, no resolve ran");

    restore(fbo.rbs[0], 4, GL_RGBA8);
    let (rb, st, d, e, px) = observe(&fbo);
    assert_eq!((rb, st, d, e), (4, GL_FRAMEBUFFER_COMPLETE, Some(4), GL_NO_ERROR), "4x again");
    assert!(px.iter().all(|p| *p == RESOLVED), "4x again resolves");
}

/// Same count, another size: still 4x and complete; the resolve of the
/// whole new size into a destination of the old size is a scaled resolve
/// (GL_INVALID_OPERATION), the old size's rectangle is accepted.
#[test]
fn changed_size_same_count() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    restore_sized(fbo.rbs[0], 4, GL_RGBA8, 16, 16);
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(try_draw(fbo.fb), Some(4));
    let dst = dst_1x();
    assert_eq!(blit(fbo.fb, dst.fb, [0, 0, 16, 16], FULL), GL_INVALID_OPERATION, "scaled resolve");
    assert!(pixels(dst.fb).iter().all(|p| *p == [0; 4]), "a refused blit writes nothing");
    assert_eq!(blit(fbo.fb, dst.fb, FULL, FULL), GL_NO_ERROR, "same rectangle, a corner of the source");
    assert!(pixels(dst.fb).iter().all(|p| *p == RESOLVED));
    // and back to the small size
    restore(fbo.rbs[0], 4, GL_RGBA8);
    assert_eq!(try_draw(fbo.fb), Some(4));
    assert_eq!(blit(fbo.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
}

/// Same count, another format: still 4x and complete. A resolve into the
/// RGBA8 destination of the old format is a format mismatch
/// (GL_INVALID_OPERATION); into a destination of the new format it works.
#[test]
fn changed_format_same_count() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    restore(fbo.rbs[0], 4, GL_RGBA4);
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(try_draw(fbo.fb), Some(4));
    let rgba8 = dst_1x();
    assert_eq!(blit(fbo.fb, rgba8.fb, FULL, FULL), GL_INVALID_OPERATION, "RGBA4 -> RGBA8");
    assert!(pixels(rgba8.fb).iter().all(|p| *p == [0; 4]));
    let rgba4 = framebuffer(0, &[GL_RGBA4]).unwrap();
    assert_eq!(blit(fbo.fb, rgba4.fb, FULL, FULL), GL_NO_ERROR, "RGBA4 -> RGBA4");
}

/// With two colour attachments, re-storing one of them to 1x makes the FBO
/// incomplete (GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE): the draw is refused
/// and the resolve blit from it is GL_INVALID_FRAMEBUFFER_OPERATION. Back to
/// 4x it is complete and draws 4x.
#[test]
fn one_of_two_attachments_restored() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8, GL_RGBA8]).unwrap();
    assert_eq!(try_draw(fbo.fb), Some(4));
    restore(fbo.rbs[1], 0, GL_RGBA8);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE);
    assert_eq!(try_draw(fbo.fb), None);
    let dst = dst_1x();
    assert_eq!(blit(fbo.fb, dst.fb, FULL, FULL), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(pixels(dst.fb).iter().all(|p| *p == [0; 4]));
    restore(fbo.rbs[1], 4, GL_RGBA8);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(try_draw(fbo.fb), Some(4));
    assert_eq!(blit(fbo.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
}

/// Both attachments re-stored to 1x together: complete again at 1x, the draw
/// has 1 sample.
#[test]
fn both_attachments_restored_to_single() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8, GL_RGBA8]).unwrap();
    restore(fbo.rbs[0], 0, GL_RGBA8);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE, "half way");
    restore(fbo.rbs[1], 0, GL_RGBA8);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(try_draw(fbo.fb), Some(1));
}

/// glRenderbufferStorage on a renderbuffer that was 4x: 0 samples, the
/// attached FBO draws 1x and its blit is a plain copy.
#[test]
fn plain_storage_after_four_x() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    // SAFETY: plain GL calls on the attached renderbuffer.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, fbo.rbs[0]);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let (rb, st, d, e, px) = observe(&fbo);
    assert_eq!((rb, st, d, e), (0, GL_FRAMEBUFFER_COMPLETE, Some(1), GL_NO_ERROR));
    assert_eq!(px, OFF);
    // and again 4x, then plain with another format and size
    restore(fbo.rbs[0], 4, GL_RGBA8);
    assert_eq!(rb_samples(fbo.rbs[0]), 4);
    // SAFETY: as above.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 16, 16) };
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(rb_samples(fbo.rbs[0]), 0);
    assert_eq!(try_draw(fbo.fb), Some(1));
}

/// glRenderbufferStorage with an unsupported format keeps the error and,
/// being refused, leaves the 4x storage as it was.
#[test]
fn refused_plain_storage_keeps_four_x() {
    let _g = context_ms4();
    program();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    // SAFETY: plain GL calls on the attached renderbuffer.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, fbo.rbs[0]);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, -1, 8);
    }
    assert_eq!(err(), GL_INVALID_VALUE);
    assert_eq!(rb_samples(fbo.rbs[0]), 4, "the failed call changed nothing");
    assert_eq!(try_draw(fbo.fb), Some(4));
}

/* ---- re-storage of the read framebuffer of a blit sequence ---------------- */

/// A 4x draw is pending, the renderbuffer is re-stored to 4x, then resolved:
/// the blit is accepted, waits for the jobs, and a redraw resolves into the
/// next destination.
#[test]
fn restore_with_a_job_pending_then_blit() {
    let _g = context_ms4();
    let src = drawn_4x();
    restore(src.rbs[0], 4, GL_RGBA8);
    let dst = dst_1x();
    assert_eq!(blit(src.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
    assert!(PENDING.lock().unwrap().is_empty(), "the blit waited for the jobs");
    let dst2 = dst_1x();
    assert_eq!(try_draw(src.fb), Some(4));
    assert_eq!(blit(src.fb, dst2.fb, FULL, FULL), GL_NO_ERROR);
    assert!(pixels(dst2.fb).iter().all(|p| *p == RESOLVED), "the new storage resolves");
}

/// Draw, resolve, re-store, draw, resolve: both resolves are accepted; the
/// first destination keeps its copy, the second gets the new job's colour.
#[test]
fn restore_between_two_blits() {
    let _g = context_ms4();
    let src = drawn_4x();
    let dst1 = dst_1x();
    assert_eq!(blit(src.fb, dst1.fb, FULL, FULL), GL_NO_ERROR);
    assert!(pixels(dst1.fb).iter().all(|p| *p == RESOLVED));
    restore(src.rbs[0], 4, GL_RGBA8);
    let dst2 = dst_1x();
    assert_eq!(try_draw(src.fb), Some(4));
    assert_eq!(blit(src.fb, dst2.fb, FULL, FULL), GL_NO_ERROR);
    assert!(pixels(dst2.fb).iter().all(|p| *p == RESOLVED));
    assert!(pixels(dst1.fb).iter().all(|p| *p == RESOLVED), "the first copy stays");
}

/// A 4x draw is pending and the renderbuffer is re-stored to 1x while the
/// FBO is the read framebuffer: the blit is a plain 1x copy (accepted, no
/// resolve), and a blit with a 4x destination is not made of it.
#[test]
fn restore_to_single_while_read_framebuffer() {
    let _g = context_ms4();
    let src = drawn_4x();
    let dst = dst_1x();
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    restore(src.rbs[0], 0, GL_RGBA8);
    assert_eq!(blit(src.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
    assert!(pixels(dst.fb).iter().all(|p| *p == [0; 4]), "nothing of the old 4x job survives in the new storage");
    assert!(PENDING.lock().unwrap().is_empty());
    // a 1x source into a 4x destination stays refused
    let ms = framebuffer(4, &[GL_RGBA8]).unwrap();
    assert_eq!(blit(src.fb, ms.fb, FULL, FULL), GL_INVALID_OPERATION, "1x -> 4x");
}

/// The read framebuffer's renderbuffer is re-stored in a bigger size between
/// two blits: the old rectangle still resolves, the new full size does not.
#[test]
fn restore_bigger_between_blits() {
    let _g = context_ms4();
    let src = drawn_4x();
    let dst = dst_1x();
    assert_eq!(blit(src.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
    restore_sized(src.rbs[0], 4, GL_RGBA8, 16, 16);
    assert_eq!(try_draw(src.fb), Some(4));
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 16, 16], FULL), GL_INVALID_OPERATION);
    assert_eq!(blit(src.fb, dst.fb, FULL, FULL), GL_NO_ERROR);
}

/// A source rectangle outside the new, smaller storage: the blit clips as
/// a blit does on a 1x source (the read rectangle may exceed the buffer), but
/// a resolve may not scale, so the destination rectangle must clip with it
/// or the call is GL_INVALID_OPERATION; whichever, no panic and no write
/// past the destination.
#[test]
fn restore_smaller_then_old_rectangle() {
    let _g = context_ms4();
    let src = drawn_4x();
    restore_sized(src.rbs[0], 4, GL_RGBA8, 4, 4);
    assert_eq!(try_draw(src.fb), Some(4));
    let dst = dst_1x();
    let e = blit(src.fb, dst.fb, FULL, FULL);
    assert!(e == GL_NO_ERROR || e == GL_INVALID_OPERATION, "got {e:#x}");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(pixels(dst.fb).len(), 64);
}
