// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample renderbuffers, the GL core's half, on the host:
//! glInvalidateFramebuffer and glInvalidateSubFramebuffer on 4x draw and read
//! framebuffers (ES 3.0.6 4.5.1; docs/notes/es3-msaa-renderbuffers.md (b)6).
//! Only what the spec and the GL core define is asserted: the errors, the
//! samples a later draw records, that a resolve blit after an invalidate is
//! accepted. Pixel contents after an invalidate are undefined and not read.
//!
//! The stand-in back end says `max_samples` 4 (copied from
//! tests/es3_msaa_gl.rs, which this file does not edit). Its `finish` stands
//! in for the job-end resolve: it writes the resolved colour into a 4x
//! target that was drawn, and not before.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_invalidate
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]
// The stand-in tables are copied from tests/es3_msaa_gl.rs; some pieces are unused here.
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

/// glFinish, which must leave no error.
fn finish() {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR);
}

/* ---- helpers ------------------------------------------------------------ */

/// A complete 8x8 single-sample RGBA8 texture framebuffer (the resolve
/// destination), left bound; the texture is leaked to the end of the test.
fn resolve_dst() -> GLuint {
    let tex = texture();
    let mut fb = 0;
    // SAFETY: plain GL calls on names made here.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    }
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    fb
}

/// glInvalidateFramebuffer / glInvalidateSubFramebuffer of `atts` on `target`
/// and the GL error.
fn invalidate(target: GLenum, atts: &[GLenum]) -> GLenum {
    // SAFETY: `atts` is readable for its length.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glInvalidateFramebuffer(target, atts.len() as GLsizei, atts.as_ptr());
    }
    err()
}

fn invalidate_sub(target: GLenum, atts: &[GLenum], r: [GLint; 4]) -> GLenum {
    // SAFETY: as above.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glInvalidateSubFramebuffer(target, atts.len() as GLsizei, atts.as_ptr(), r[0], r[1], r[2], r[3]);
    }
    err()
}

/// `src` bound as the draw framebuffer (GL_FRAMEBUFFER), invalidate with
/// both entry points on both targets.
const TARGETS: [GLenum; 3] = [GL_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER, GL_READ_FRAMEBUFFER];

/* ---- the errors, on a 4x draw framebuffer ------------------------------- */

/// ES 3.0.6 4.5.1 on a 4x framebuffer object bound for drawing: valid
/// attachment points are no error on every target, a bad enum is
/// GL_INVALID_ENUM, a negative count or size GL_INVALID_VALUE,
/// GL_COLOR_ATTACHMENTm at or past GL_MAX_COLOR_ATTACHMENTS
/// GL_INVALID_OPERATION.
#[test]
fn errors_on_a_4x_draw_fbo() {
    let _g = context_ms4();
    let (e, ds) = storage(4, GL_DEPTH24_STENCIL8);
    assert_eq!(e, GL_NO_ERROR);
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    // SAFETY: names made here.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let max = geti(GL_MAX_COLOR_ATTACHMENTS) as GLenum;
    assert!(max >= 4, "ES 3.0 minimum");
    for target in [GL_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER] {
        for ok in [
            &[GL_COLOR_ATTACHMENT0][..],
            &[GL_DEPTH_ATTACHMENT],
            &[GL_STENCIL_ATTACHMENT],
            &[GL_DEPTH_STENCIL_ATTACHMENT],
            &[GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT],
            &[],
        ] {
            assert_eq!(invalidate(target, ok), GL_NO_ERROR, "{target:#x} {ok:#x?}");
            assert_eq!(invalidate_sub(target, ok, [0, 0, 4, 4]), GL_NO_ERROR, "sub {target:#x} {ok:#x?}");
        }
        // a colour point the framebuffer does not use is still a point: no error
        assert_eq!(invalidate(target, &[GL_COLOR_ATTACHMENT0 + 1]), GL_NO_ERROR);
        // bad enums
        for bad in [GL_RGBA8, GL_COLOR, GL_DEPTH, GL_STENCIL, GL_TEXTURE_2D, 0] {
            assert_eq!(invalidate(target, &[bad]), GL_INVALID_ENUM, "{bad:#x}");
            assert_eq!(invalidate_sub(target, &[bad], FULL), GL_INVALID_ENUM, "sub {bad:#x}");
        }
        // a bad enum after a good one
        assert_eq!(invalidate(target, &[GL_COLOR_ATTACHMENT0, GL_RGBA8]), GL_INVALID_ENUM);
        // beyond the maximum
        let far = GL_COLOR_ATTACHMENT0 + max;
        assert_eq!(invalidate(target, &[far]), GL_INVALID_OPERATION);
        assert_eq!(invalidate_sub(target, &[far], FULL), GL_INVALID_OPERATION);
        assert_eq!(invalidate(target, &[GL_COLOR_ATTACHMENT0 + max - 1]), GL_NO_ERROR);
        // negative sizes
        assert_eq!(invalidate_sub(target, &[GL_COLOR_ATTACHMENT0], [0, 0, -1, 4]), GL_INVALID_VALUE);
        assert_eq!(invalidate_sub(target, &[GL_COLOR_ATTACHMENT0], [0, 0, 4, -1]), GL_INVALID_VALUE);
        // SAFETY: one readable enum; a negative count reads none.
        unsafe { glInvalidateFramebuffer(target, -1, [GL_COLOR_ATTACHMENT0].as_ptr()) };
        assert_eq!(err(), GL_INVALID_VALUE);
        // a rectangle outside the framebuffer is legal
        assert_eq!(invalidate_sub(target, &[GL_COLOR_ATTACHMENT0], [100, 100, 4, 4]), GL_NO_ERROR);
        assert_eq!(invalidate_sub(target, &[GL_COLOR_ATTACHMENT0], [-4, -4, 100, 100]), GL_NO_ERROR);
    }
    // the target
    assert_eq!(invalidate(GL_RENDERBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_INVALID_ENUM);
    assert_eq!(invalidate_sub(GL_TEXTURE_2D, &[GL_COLOR_ATTACHMENT0], FULL), GL_INVALID_ENUM);
    // the window's names do not name an object's points
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR]), GL_INVALID_ENUM);
    // an object's points do not name the window's
    // SAFETY: plain GL calls.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_INVALID_ENUM);
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR]), GL_NO_ERROR);
    drop(fbo);
    // SAFETY: a name made here.
    unsafe { glDeleteRenderbuffers(1, &ds) };
}

/// The same errors with the 4x framebuffer bound only for reading: the
/// GL_READ_FRAMEBUFFER target is checked against it.
#[test]
fn errors_on_a_4x_read_fbo() {
    let _g = context_ms4();
    let src = framebuffer(4, &[GL_RGBA8]).unwrap();
    let dst = resolve_dst();
    // SAFETY: names made here.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
    }
    let far = GL_COLOR_ATTACHMENT0 + geti(GL_MAX_COLOR_ATTACHMENTS) as GLenum;
    assert_eq!(invalidate(GL_READ_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert_eq!(invalidate_sub(GL_READ_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], [1, 1, 4, 4]), GL_NO_ERROR);
    assert_eq!(invalidate(GL_READ_FRAMEBUFFER, &[GL_DEPTH_ATTACHMENT]), GL_NO_ERROR);
    assert_eq!(invalidate(GL_READ_FRAMEBUFFER, &[GL_RGBA8]), GL_INVALID_ENUM);
    assert_eq!(invalidate(GL_READ_FRAMEBUFFER, &[far]), GL_INVALID_OPERATION);
    assert_eq!(invalidate_sub(GL_READ_FRAMEBUFFER, &[far], FULL), GL_INVALID_OPERATION);
    assert_eq!(invalidate_sub(GL_READ_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], [0, 0, -1, 4]), GL_INVALID_VALUE);
    assert_eq!(invalidate_sub(GL_READ_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0], [0, 0, 4, -1]), GL_INVALID_VALUE);
    // the draw side is the 1x destination: its own points are valid
    assert_eq!(invalidate(GL_DRAW_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    // the invalidate did not change the binding or the sample count
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 0, "the draw framebuffer is 1x");
    // SAFETY: plain GL calls.
    unsafe { glBindFramebuffer(GL_DRAW_FRAMEBUFFER, src.fb) };
    assert_eq!(geti(GL_SAMPLES), 4);
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 1);
    // SAFETY: names made here.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &dst);
    }
}

/// Invalidating a framebuffer that is not complete is no error either (ES
/// 3.0.6 4.5.1 names no completeness condition).
#[test]
fn incomplete_4x_fbo_may_be_invalidated() {
    let _g = context_ms4();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    // a 1x depth renderbuffer beside the 4x colour: GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE
    let (e, ds) = storage(0, GL_DEPTH_COMPONENT16);
    assert_eq!(e, GL_NO_ERROR);
    // SAFETY: names made here.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds) };
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE);
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT]), GL_NO_ERROR);
    assert_eq!(invalidate_sub(GL_FRAMEBUFFER, &[GL_DEPTH_ATTACHMENT], FULL), GL_NO_ERROR);
    // SAFETY: names made here.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, 0);
        glDeleteRenderbuffers(1, &ds);
    }
    drop(fbo);
}

/* ---- draws after an invalidate ----------------------------------------- */

/// A draw after glInvalidateFramebuffer or glInvalidateSubFramebuffer of the
/// 4x colour attachment still records 4 samples, and the 4x framebuffer's
/// GL_SAMPLES / GL_RENDERBUFFER_SAMPLES are unchanged.
#[test]
fn draw_after_invalidate_records_4_samples() {
    let _g = context_ms4();
    for (name, whole) in [("whole", true), ("sub", false)] {
        let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
        program();
        assert_eq!(draw().samples, 4, "{name}: before");
        let a = [GL_COLOR_ATTACHMENT0];
        let e = if whole { invalidate(GL_FRAMEBUFFER, &a) } else { invalidate_sub(GL_FRAMEBUFFER, &a, [2, 2, 3, 3]) };
        assert_eq!(e, GL_NO_ERROR, "{name}");
        assert_eq!(geti(GL_SAMPLES), 4, "{name}");
        assert_eq!(rb_samples(fbo.rbs[0]), 4, "{name}");
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{name}");
        let s = draw();
        assert!(s.draws && s.samples == 4, "{name}: {s:?}");
        // and again after a second invalidate with nothing drawn in between
        assert_eq!(invalidate(GL_FRAMEBUFFER, &a), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &a), GL_NO_ERROR);
        assert_eq!(draw().samples, 4, "{name}: after two");
        finish();
        drop(fbo);
    }
}

/// An invalidate of the depth and stencil of a 4x framebuffer does not turn
/// its draws single-sample either.
#[test]
fn draw_after_depth_stencil_invalidate_records_4_samples() {
    let _g = context_ms4();
    let fbo = framebuffer(4, &[GL_RGBA8]).unwrap();
    let (e, ds) = storage(4, GL_DEPTH24_STENCIL8);
    assert_eq!(e, GL_NO_ERROR);
    // SAFETY: names made here.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    program();
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT]), GL_NO_ERROR);
    assert_eq!(draw().samples, 4);
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_DEPTH_STENCIL_ATTACHMENT, GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert_eq!(draw().samples, 4);
    finish();
    // SAFETY: names made here.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0);
        glDeleteRenderbuffers(1, &ds);
    }
    drop(fbo);
}

/* ---- resolve after an invalidate ---------------------------------------- */

/// A resolve blit whose 4x source was invalidated (before or after the draw,
/// whole or sub) is accepted: no error from the blit nor from the
/// glFinish after it. The result is undefined (ES 3.0.6 4.5.1) and is not
/// read.
#[test]
fn resolve_after_invalidate_of_the_source_is_accepted() {
    let _g = context_ms4();
    for sub in [false, true] {
        let src = drawn_4x();
        let a = [GL_COLOR_ATTACHMENT0];
        let e = if sub {
            invalidate_sub(GL_READ_FRAMEBUFFER, &a, [0, 0, 4, 4])
        } else {
            invalidate(GL_READ_FRAMEBUFFER, &a)
        };
        assert_eq!(e, GL_NO_ERROR);
        let dst = resolve_dst();
        assert_eq!(blit(src.fb, dst, FULL, FULL), GL_NO_ERROR, "sub {sub}");
        finish();
        // and an invalidate before any draw
        let src2 = framebuffer(4, &[GL_RGBA8]).unwrap();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &a), GL_NO_ERROR);
        assert_eq!(blit(src2.fb, dst, FULL, FULL), GL_NO_ERROR, "never drawn, sub {sub}");
        finish();
        // the source keeps its sample count and can be drawn into again
        // SAFETY: plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, src.fb) };
        assert_eq!(geti(GL_SAMPLES), 4);
        assert_eq!(draw().samples, 4);
        assert_eq!(blit(src.fb, dst, FULL, FULL), GL_NO_ERROR);
        finish();
        // SAFETY: a name made here.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &dst);
        }
    }
}

/// The blit's errors do not depend on an invalidate: a scaled resolve is
/// still GL_INVALID_OPERATION after the source was invalidated.
#[test]
fn resolve_errors_are_unchanged_by_an_invalidate() {
    let _g = context_ms4();
    let src = drawn_4x();
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    let dst = resolve_dst();
    assert_eq!(blit(src.fb, dst, FULL, [0, 0, 4, 4]), GL_INVALID_OPERATION, "scaled resolve");
    assert_eq!(blit(src.fb, dst, [0, 0, 4, 4], [1, 1, 5, 5]), GL_INVALID_OPERATION, "region mismatch");
    assert_eq!(blit(src.fb, dst, FULL, FULL), GL_NO_ERROR);
    finish();
    // SAFETY: a name made here.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &dst);
    }
}

/// The 1x resolve destination is invalidated before the blit: no error, the
/// blit that overwrites it is accepted, and the destination keeps 0 samples.
/// (A whole-destination blit makes the invalidate moot; its pixels are not
/// asserted.)
#[test]
fn invalidating_the_1x_destination_before_the_blit() {
    let _g = context_ms4();
    let src = drawn_4x();
    let dst = resolve_dst();
    for sub in [false, true] {
        let a = [GL_COLOR_ATTACHMENT0];
        let e = if sub { invalidate_sub(GL_FRAMEBUFFER, &a, FULL) } else { invalidate(GL_DRAW_FRAMEBUFFER, &a) };
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(geti(GL_SAMPLE_BUFFERS), 0);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(blit(src.fb, dst, FULL, FULL), GL_NO_ERROR, "sub {sub}");
    }
    finish();
    // and a partial blit into an invalidated destination
    assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR);
    assert_eq!(blit(src.fb, dst, [0, 0, 4, 4], [0, 0, 4, 4]), GL_NO_ERROR);
    finish();
    // SAFETY: a name made here.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &dst);
    }
}

/// Invalidating the 4x source and the 1x destination both, then resolving.
#[test]
fn invalidating_both_sides_then_resolving() {
    let _g = context_ms4();
    let src = drawn_4x();
    let dst = resolve_dst();
    let a = [GL_COLOR_ATTACHMENT0];
    assert_eq!(invalidate(GL_FRAMEBUFFER, &a), GL_NO_ERROR);
    // SAFETY: names made here.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, src.fb) };
    assert_eq!(invalidate(GL_FRAMEBUFFER, &a), GL_NO_ERROR);
    assert_eq!(blit(src.fb, dst, FULL, FULL), GL_NO_ERROR);
    finish();
    // SAFETY: a name made here.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &dst);
    }
}
