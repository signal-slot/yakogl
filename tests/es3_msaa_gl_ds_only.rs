// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample renderbuffers, the GL core's half, on the host: a 4x
//! framebuffer whose only attachment is depth/stencil (no colour), and a
//! depth-only or stencil-only resolve out of it into a 1x framebuffer that
//! is depth/stencil-only too (docs/notes/es3-msaa-renderbuffers.md (b)8;
//! src/gl/blit.rs, src/gl/draw.rs).
//!
//! The stand-in back end says `max_samples` 4 and keeps depth/stencil planes
//! per object (`depth_resolve`, `stencil_resolve`, `ds_write`), one sample a
//! pixel; its `draw` records what each draw was handed. The stand-in and its
//! helpers are copied from tests/es3_msaa_gl.rs and tests/es3_msaa_gl_ds.rs.
//!
//! Not repeated here (already asserted elsewhere): a whole-plane D24S8
//! depth-only and stencil-only resolve (es3_msaa_gl_ds.rs `depth24_stencil8_*`,
//! es3_msaa_gl_blitmask.rs `missing_attachments_are_skipped`), GL_LINEAR with
//! a depth or stencil mask (es3_msaa_gl_ds.rs `linear_with_depth_or_stencil_*`,
//! es3_msaa_gl_blit_errors.rs, es3_msaa_gl_blitmask.rs `linear_filter`) and a
//! DEPTH_COMPONENT16 / DEPTH24_STENCIL8 mismatch (es3_msaa_gl_ds.rs
//! `depth_format_mismatch_is_invalid_operation`). What is new: the sample
//! queries of a framebuffer with no colour, a draw into one, and resolves of a
//! sub-rectangle between two such framebuffers.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_ds_only
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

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

/// What one draw handed the stand-in, of the fields a depth/stencil-only
/// framebuffer sets.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    samples: u8,
    target_gpu: u64,
    target_wh: (u32, u32),
    target_id: u32,
    num_targets: u8,
    target0_gpu: u64,
    color_write: bool,
    color_mask: u8,
    depth_id: u32,
    stencil_id: u32,
    ds_wh: (u32, u32),
}

/// Every draw the stand-in got.
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen {
        index_count: d.index_count,
        samples: d.samples,
        target_gpu: d.target_gpu,
        target_wh: (d.target_w, d.target_h),
        target_id: d.target_id,
        num_targets: d.num_targets,
        target0_gpu: d.targets[0].gpu,
        color_write: d.color_write,
        color_mask: d.color_mask,
        depth_id: d.depth_id,
        stencil_id: d.stencil_id,
        ds_wh: (d.ds_w, d.ds_h),
    });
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
    name: c"es3-msaa-gl-ds-only".as_ptr() as *const c_char,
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

/// [`BACKEND`] with the multisample capability on, keeping depth/stencil
/// planes per object and reading them back one sample a pixel (note (b)8).
static BACKEND_MS4_DS: YakoglBackend = YakoglBackend {
    max_samples: 4,
    depth_resolve: Some(b_depth_resolve),
    stencil_resolve: Some(b_stencil_resolve),
    ds_write: Some(b_ds_write),
    ..BACKEND
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context on [`BACKEND_MS4_DS`], the records cleared.
fn context_ms4() -> MutexGuard<'static, ()> {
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
        backend::g_backend = &BACKEND_MS4_DS;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    DS_READS.lock().unwrap().clear();
    DS_WRITES.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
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

/* ---- framebuffers, the draw and the blit --------------------------------- */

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
        }
    }
}

/// `glRenderbufferStorageMultisample(.., samples, format, 8, 8)` on a fresh
/// renderbuffer: its error and the renderbuffer (left bound).
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, 8, 8);
    }
    (err(), rb)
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

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// A bound 8x8 framebuffer whose only attachment is a renderbuffer of
/// `samples` and `format` at the depth, stencil or depth-stencil point; it
/// must be complete.
fn ds_fbo(samples: GLsizei, format: GLenum) -> Fbo {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, rb) = storage(samples, format);
    let fbo = Fbo { fb, rbs: vec![rb] };
    assert_eq!(e, GL_NO_ERROR, "storage {samples} x {format:#x}");
    let point = match format {
        GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8 => GL_DEPTH_STENCIL_ATTACHMENT,
        GL_STENCIL_INDEX8 => GL_STENCIL_ATTACHMENT,
        _ => GL_DEPTH_ATTACHMENT,
    };
    // SAFETY: a renderbuffer this test made, on the bound framebuffer.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb) };
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{samples} x {format:#x}");
    fbo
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

/// The current program: one float output (it goes nowhere without colour).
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

/// Draw one triangle over the bound framebuffer with the depth and stencil
/// tests on, finish, and hand back what the back end was given for it.
fn draw() -> Seen {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    program();
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw; plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.index_count != 0).expect("the draw reached the back end")
}

/// glBlitFramebuffer from `read` to `draw_fb` with `mask` and `filter`; the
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
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(src[0], src[1], src[2], src[3], dst[0], dst[1], dst[2], dst[3], mask, filter);
    }
    err()
}

const D: GLbitfield = GL_DEPTH_BUFFER_BIT;
const S: GLbitfield = GL_STENCIL_BUFFER_BIT;

/// The writes of a plane with pixels in them (a write of none is the "can it
/// be written" probe), sorted by plane.
fn writes() -> Vec<DsWrite> {
    let mut w: Vec<DsWrite> = DS_WRITES.lock().unwrap().iter().copied().filter(|w| w.4 * w.5 != 0).collect();
    w.sort_by_key(|w| w.1);
    w
}

/* ---- completeness and the sample queries --------------------------------- */

/// A framebuffer whose only attachment is 4x depth/stencil is complete and
/// says 4 samples; its 1x twin says none.
#[test]
fn ds_only_4x_is_complete_and_reports_four_samples() {
    let _g = context_ms4();
    assert_eq!(geti(GL_MAX_SAMPLES), 4);
    for format in [GL_DEPTH24_STENCIL8, GL_DEPTH_COMPONENT16, GL_DEPTH32F_STENCIL8, GL_STENCIL_INDEX8] {
        let f = ds_fbo(4, format);
        assert_eq!(rb_samples(f.rbs[0]), 4, "{format:#x}");
        // SAFETY: plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, f.fb) };
        assert_eq!(geti(GL_SAMPLES), 4, "{format:#x}");
        assert_eq!(geti(GL_SAMPLE_BUFFERS), 1, "{format:#x}");
        let one = ds_fbo(0, format);
        assert_eq!(rb_samples(one.rbs[0]), 0, "{format:#x}");
        assert_eq!((geti(GL_SAMPLES), geti(GL_SAMPLE_BUFFERS)), (0, 0), "{format:#x} 1x");
    }
}

/// A draw into a 4x DEPTH24_STENCIL8-only framebuffer reaches the back end
/// with 4 samples, no colour target and no colour written, the depth and
/// stencil buffer at its size.
#[test]
fn draw_into_ds_only_4x_has_four_samples_and_no_colour() {
    let _g = context_ms4();
    let f = ds_fbo(4, GL_DEPTH24_STENCIL8);
    let d = draw();
    assert_eq!(d.samples, 4, "{d:?}");
    assert_eq!((d.target_gpu, d.target0_gpu), (0, 0), "no colour target: {d:?}");
    assert!(d.num_targets <= 1, "{d:?}");
    assert_eq!(d.target_id, 0, "no colour object to key samples on: {d:?}");
    assert_eq!(d.target_wh, (8, 8), "the depth/stencil size: {d:?}");
    assert!(!d.color_write && d.color_mask == 0, "no colour written: {d:?}");
    assert_ne!(d.depth_id, 0, "{d:?}");
    assert_eq!(d.depth_id, d.stencil_id, "one D24S8 object holds both: {d:?}");
    assert_eq!(d.ds_wh, (8, 8), "{d:?}");
    drop(f);
}

/* ---- depth-only and stencil-only resolves between ds-only framebuffers --- */

/// A drawn 4x D24S8-only source resolved with `mask` (one plane) over the
/// same sub-rectangle into a 1x D24S8-only destination: the one plane is
/// read from the 4x object and written into the other over that rectangle.
fn sub_rect_case(mask: GLbitfield, plane: u32, value: u32) {
    let _g = context_ms4();
    let dst = ds_fbo(0, GL_DEPTH24_STENCIL8);
    let src = ds_fbo(4, GL_DEPTH24_STENCIL8);
    let src_id = draw().depth_id;
    DS_READS.lock().unwrap().clear();
    DS_WRITES.lock().unwrap().clear();
    let r = [2, 1, 6, 7];
    assert_eq!(blit_with(src.fb, dst.fb, r, r, mask, GL_NEAREST), GL_NO_ERROR, "mask {mask:#x}");
    let w = writes();
    assert_eq!(w.len(), 1, "one plane written: {w:?}");
    let x = w[0];
    assert_ne!(x.0, src_id, "written into the destination, not the source: {w:?}");
    assert_eq!((x.1, x.6), (plane, value), "the plane and what the source holds: {w:?}");
    assert_eq!((x.2, x.3, x.4, x.5), (2, 1, 4, 6), "the rectangle's extent: {w:?}");
    let reads = DS_READS.lock().unwrap().clone();
    assert!(reads.iter().any(|r| r.0 == src_id), "the 4x source's plane was read: {reads:?}");
    assert!(reads.iter().all(|r| (r.1, r.2) == (8, 8)), "the source read whole, 8x8: {reads:?}");
}

#[test]
fn depth_only_sub_rectangle_resolve() {
    sub_rect_case(D, backend::DS_PLANE_DEPTH, DEPTH.to_bits());
}

#[test]
fn stencil_only_sub_rectangle_resolve() {
    sub_rect_case(S, backend::DS_PLANE_STENCIL, STENCIL as u32);
}
