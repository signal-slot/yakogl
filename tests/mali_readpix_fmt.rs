// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 228 negapi_readpix_fmt on the Mali (NanoPC-T6 sweep
//! tools/cts/log/2026-12-11-t6-sweep-750dec0b/, issue #4496): the API sequence
//! of the case and the errors the GL core answers on a `gpu-mali` build
//! without `msaa-fbo`, which is the build panthor-gltest runs.
//!
//! The Mali samples the RGBA32I and RGBA32UI texel classes
//! (`SAMPLED_TEXFMTS`, tests/mali_tex_int32.rs) and renders both surfaces
//! (`INTEGER_RT_FORMATS`), so the case's two integer steps run: each
//! texture is storage, a complete colour attachment, and its float read is
//! GL_INVALID_OPERATION. It keeps no multisample storage (`max_samples` 0,
//! GL_MAX_SAMPLES 1), so ES 3.0 answers
//! glRenderbufferStorageMultisample(4, RGBA8) with GL_INVALID_OPERATION: not
//! a defect of the GL core (tests/es3_negapi_readpixels.rs pins the rules
//! under a back end that has the capability) but a capability this build
//! lacks. The case judges by capability, as cases 223 and 201 do: it runs
//! each part the build has and skips by name the one it has not. This test
//! pins the error that skip is keyed on, and the parts that are checked (the
//! RGBA8 and integer reads, the one-sample renderbuffer read).
//!
//! No GPU runs: the stand-in back end draws nothing. Not in a `report-es2`
//! build, nor with `msaa-fbo` (then GL_MAX_SAMPLES is 4 and the case runs
//! whole).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_readpix_fmt
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "gpu-mali",
    feature = "shaderc-online",
    not(feature = "msaa-fbo"),
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::{glGetError, glGetIntegerv};
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host ---------------------------------------------- */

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
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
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

/// The Mali table's facts that case 228 meets: `max_samples` 0 (no `msaa-fbo`;
/// asserted against the real table below). The texel and surface masks are
/// the build's (`gpu-mali`), not this table's.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"mali-readpix-fmt".as_ptr() as *const c_char,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!context::gl_context_create(16, 16).is_null());
        });
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        while glGetError() != GL_NO_ERROR {}
    }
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
    assert_eq!(err(), GL_NO_ERROR, "glGetIntegerv({pname:#x})");
    v
}

/// A framebuffer object bound to GL_FRAMEBUFFER, and what is attached to its
/// colour 0; all of it deleted and the default framebuffer bound on drop.
struct Fbo {
    fb: GLuint,
    tex: GLuint,
    rb: GLuint,
}

impl Fbo {
    fn new() -> Fbo {
        let mut fb = 0;
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        assert_eq!(err(), GL_NO_ERROR);
        Fbo { fb, tex: 0, rb: 0 }
    }

    /// A 32 x 32 texture of `internalformat` (dEQP's sizes) as colour 0: the
    /// error of its glTexImage2D.
    fn texture(&mut self, internalformat: GLenum, format: GLenum, type_: GLenum) -> GLenum {
        // SAFETY: room for one name; no pixels; plain GL calls.
        unsafe {
            glGenTextures(1, &mut self.tex);
            glBindTexture(GL_TEXTURE_2D, self.tex);
            glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, 32, 32, 0, format, type_, core::ptr::null());
            let e = glGetError();
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, self.tex, 0);
            e
        }
    }

    /// A 32 x 32 RGBA8 renderbuffer of `samples` as colour 0: the error of
    /// its glRenderbufferStorageMultisample.
    fn renderbuffer(&mut self, samples: GLsizei) -> GLenum {
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut self.rb);
            glBindRenderbuffer(GL_RENDERBUFFER, self.rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, 32, 32);
            let e = glGetError();
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, self.rb);
            e
        }
    }

    fn status(&self) -> GLenum {
        // SAFETY: plain GL call.
        unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
    }
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made (0 is ignored).
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(1, &self.tex);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

/// The error of a one-pixel glReadPixels at the origin.
fn read(format: GLenum, type_: GLenum) -> GLenum {
    let mut px = [0u8; 16];
    // SAFETY: one pixel of at most 16 bytes into `px`.
    unsafe { glReadPixels(0, 0, 1, 1, format, type_, px.as_mut_ptr() as *mut c_void) };
    err()
}

/// The numbers the rig stands in for are the real table's.
#[test]
fn the_real_mali_table_keeps_no_samples() {
    assert_eq!(yakogl::mali::backend::yakogl_backend_mali.max_samples, BACKEND.max_samples);
    let ints = backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32I)
        | backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32UI);
    assert_eq!(backend::sampled_texfmts() & ints, ints);
}

/// Case 228's first three steps for RGBA8: the attachment is complete and
/// the float read is GL_INVALID_OPERATION; the part that stays checked.
#[test]
fn rgba8_read_as_float_is_invalid_operation() {
    let _g = context();
    let mut f = Fbo::new();
    assert_eq!(f.texture(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE), GL_NO_ERROR);
    assert_eq!(f.status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(read(GL_RGBA, GL_FLOAT), GL_INVALID_OPERATION);
}

/// Case 228's integer steps: the 32-bit integer textures are storage
/// (the classes are sampled), complete colour attachments (the surfaces are
/// rendered), and read as GL_RGBA / GL_FLOAT they are GL_INVALID_OPERATION
/// (ES 3.0 4.3.1: an integer buffer reads only as an integer format).
#[test]
fn rgba32_integer_textures_are_attachments_whose_float_read_is_refused() {
    for (ifmt, type_) in [(GL_RGBA32I, GL_INT), (GL_RGBA32UI, GL_UNSIGNED_INT)] {
        let _g = context();
        let mut f = Fbo::new();
        assert_eq!(f.texture(ifmt, GL_RGBA_INTEGER, type_), GL_NO_ERROR, "{ifmt:#x}");
        assert_eq!(err(), GL_NO_ERROR, "{ifmt:#x}: the attach");
        assert_eq!(f.status(), GL_FRAMEBUFFER_COMPLETE, "{ifmt:#x}");
        assert_eq!(read(GL_RGBA, GL_FLOAT), GL_INVALID_OPERATION, "{ifmt:#x}");
    }
}

/// The skip's key: 4 samples are past GL_MAX_SAMPLES 1, the storage
/// request is GL_INVALID_OPERATION and no sample buffers appear. One sample
/// is storage with sample buffers, and its read is GL_INVALID_OPERATION: the
/// rule of the case's last step, kept checked.
#[test]
fn four_samples_are_refused_and_one_sample_read_is_not_allowed() {
    let _g = context();
    assert_eq!(geti(GL_MAX_SAMPLES), 1);
    let mut f = Fbo::new();
    assert_eq!(f.renderbuffer(4), GL_INVALID_OPERATION);
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 0);
    drop(f);
    let mut f = Fbo::new();
    assert_eq!(f.renderbuffer(1), GL_NO_ERROR);
    assert_eq!(f.status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 1);
    assert_eq!(read(GL_RGBA, GL_UNSIGNED_BYTE), GL_INVALID_OPERATION);
}
