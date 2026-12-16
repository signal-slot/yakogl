// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2's off-screen canvas on a `report-es2` build (item offscreen-depth).
//!
//! glmark2-es2 --off-screen (upstream 22c527cb, src/canvas-generic.cpp,
//! `ensure_gl_formats` and `ensure_fbo`) renders into a framebuffer object of
//! two renderbuffers whose formats it derives from the EGL config: a 32-bit
//! colour config takes GL_RGBA8 when GL_OES_rgb8_rgba8 (or GL_ARM_rgba8) is
//! listed, and a config with 24-bit depth takes GL_DEPTH_COMPONENT24 when
//! GL_OES_depth24 is listed -- and otherwise no depth format at all
//! ("DepthFormat: GL_NONE"), after which no scene runs. Both EGL configs the
//! GL core offers have 24-bit depth. Measured at 77956ef0 (c9cd9fdd2,
//! docs/notes/rpi5-deqp-glmark2.md section 7, 'Item 5 at 77956ef0'): a
//! report-es2 build neither listed GL_OES_depth24 nor took the format, on
//! every GPU.
//!
//! This builds the canvas as glmark2 does and asks for
//! GL_FRAMEBUFFER_COMPLETE. The context is made on a stand-in OSAL and back
//! end that draw nothing (as tests/es2_error_rules_fbo.rs); what is checked is
//! the GL core's answer, which reads the extension list, not the GPU. Every
//! back end stores 24 bits of depth for the format (src/gl/state.rs,
//! ALL_EXTENSION_NAMES, says how each does). Run with
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,report-es2 --test gl_offscreen_depth24
//! ```
//!
//! and on the other GPUs' builds:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,report-es2 --test gl_offscreen_depth24
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test gl_offscreen_depth24
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2 --test gl_offscreen_depth24
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,report-es2 --test gl_offscreen_depth24
//! ```
//!
//! The PowerVR and GC7000 report-es2 builds run it in the gate's bulk test
//! rows (tools/check.sh CONFIGS); the other three GPUs' builds are declared
//! here.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,report-es2

#![cfg(all(feature = "host-test", feature = "report-es2"))]

use core::ffi::{c_char, c_void, CStr};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one --- */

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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gl-offscreen-depth24".as_ptr() as *const c_char,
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
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    let e = unsafe { glGetError() };
    // SAFETY: as above.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    e
}

fn extensions() -> String {
    // SAFETY: GL_EXTENSIONS is a static NUL-terminated string.
    let p = unsafe { glGetString(GL_EXTENSIONS) };
    assert!(!p.is_null());
    // SAFETY: non-null, NUL-terminated (above).
    unsafe { CStr::from_ptr(p.cast()) }.to_str().unwrap().to_owned()
}

/// glmark2's `GLExtensions::support`: a whole-token match.
fn supported(exts: &str, name: &str) -> bool {
    exts.split(' ').any(|t| t == name)
}

/// canvas-generic.cpp `ensure_gl_formats` for an RGBA8888 config with
/// `depth_bits` of depth: the colour and depth renderbuffer formats, GL_NONE
/// where glmark2 finds none.
fn glmark2_formats(exts: &str, depth_bits: u32) -> (GLenum, GLenum) {
    let color =
        if supported(exts, "GL_ARM_rgba8") || supported(exts, "GL_OES_rgb8_rgba8") { GL_RGBA8 } else { GL_RGBA4 };
    let depth = match depth_bits {
        16 => GL_DEPTH_COMPONENT16,
        24 if supported(exts, "GL_OES_depth24") => GL_DEPTH_COMPONENT24,
        32 if supported(exts, "GL_OES_depth32") => 0x81A7, /* GL_DEPTH_COMPONENT32_OES */
        _ => GL_NONE,
    };
    (color, depth)
}

/// Both EGL configs have 24-bit depth, so glmark2 finds its depth format only
/// through GL_OES_depth24: it is listed, and the formats it picks are
/// GL_RGBA8 and GL_DEPTH_COMPONENT24 (no longer "DepthFormat: GL_NONE").
#[test]
fn glmark2_finds_a_depth_format_for_a_24_bit_config() {
    let _g = context();
    let exts = extensions();
    assert!(supported(&exts, "GL_OES_depth24"), "GL_OES_depth24 not in {exts:?}");
    assert_eq!(glmark2_formats(&exts, 24), (GL_RGBA8, GL_DEPTH_COMPONENT24));
}

/// The canvas itself (`ensure_fbo`): an RGBA8 colour renderbuffer and a
/// GL_DEPTH_COMPONENT24 depth renderbuffer of the window's size on one
/// framebuffer, which is complete; the depth renderbuffer reports 24 bits.
#[test]
fn the_offscreen_canvas_is_complete() {
    let _g = context();
    let (w, h) = (800, 600);
    let (mut fbo, mut color, mut depth) = (0, 0, 0);
    // SAFETY: plain GL calls; each pointer has room for one value.
    unsafe {
        glGenRenderbuffers(1, &mut color);
        glBindRenderbuffer(GL_RENDERBUFFER, color);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
        assert_eq!(err(), GL_NO_ERROR, "GL_RGBA8 storage");

        glGenRenderbuffers(1, &mut depth);
        glBindRenderbuffer(GL_RENDERBUFFER, depth);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT24, w, h);
        assert_eq!(err(), GL_NO_ERROR, "GL_DEPTH_COMPONENT24 storage");
        let mut v: GLint = 0;
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_INTERNAL_FORMAT, &mut v);
        assert_eq!(v as GLenum, GL_DEPTH_COMPONENT24);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_DEPTH_SIZE, &mut v);
        assert_eq!(v, 24, "GL_RENDERBUFFER_DEPTH_SIZE");
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_STENCIL_SIZE, &mut v);
        assert_eq!(v, 0, "GL_RENDERBUFFER_STENCIL_SIZE");
        assert_eq!(err(), GL_NO_ERROR);

        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth);
        assert_eq!(err(), GL_NO_ERROR, "attachments");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(err(), GL_NO_ERROR);

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(1, &color);
        glDeleteRenderbuffers(1, &depth);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// GL_OES_depth24 on its own adds a renderbuffer format only; listed with
/// GL_OES_depth_texture and GL_OES_required_internalformat (as this build
/// lists them), the latter's table 3.4 makes GL_DEPTH_COMPONENT24 a
/// glTexImage2D internal format for (DEPTH_COMPONENT, UNSIGNED_INT) and for
/// no other type, as tests/es2_report_guard.rs and
/// tests/es2_depth24_texture.rs pin (dEQP-GLES2 fbo.completeness.renderable
/// .texture.*.depth_component24).
#[test]
fn the_texture_format_follows_required_internalformat() {
    let _g = context();
    let mut tex = 0;
    // SAFETY: plain GL calls; a null pixel pointer is allowed.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            4,
            4,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
        assert_eq!(err(), GL_NO_ERROR, "DEPTH_COMPONENT24 / UNSIGNED_INT");
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            4,
            4,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            core::ptr::null(),
        );
        assert_eq!(err(), GL_INVALID_OPERATION, "DEPTH_COMPONENT24 / UNSIGNED_SHORT");
        glDeleteTextures(1, &tex);
    }
}
