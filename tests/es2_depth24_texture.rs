// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A GL_DEPTH_COMPONENT24 texture image on the ES 2.0 surface.
//!
//! dEQP-GLES2 `fbo.completeness.renderable.texture.{color0,depth,stencil}.
//! depth_component24` makes glTexImage2D(GL_DEPTH_COMPONENT24,
//! GL_DEPTH_COMPONENT, GL_UNSIGNED_INT) and expects no error, since a
//! `report-es2` build lists GL_OES_depth24, GL_OES_depth_texture and
//! GL_OES_required_internalformat (together they name the image). The
//! framebuffer is then complete only as the depth attachment. depth_image_error
//! answered GL_INVALID_VALUE ("Expected no error" on the Armadillo-X2, 3 Fail).
//! The ES 3.0 build takes the sized format in core: same expectations.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,report-es2 --test es2_depth24_texture
//! cargo test --no-default-features --features host-test,gpu-powervr --test es2_depth24_texture
//! ```
//!
//! gate: test host-test,gpu-powervr,report-es2

#![cfg(feature = "host-test")]

use core::ffi::{c_char, c_void};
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
    name: c"es2-depth24-tex".as_ptr() as *const c_char,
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
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    drain();
    g
}

fn drain() {
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
}

fn status_with(attachment: GLenum) -> GLenum {
    // SAFETY: plain GL calls on the one context; room for one name each.
    unsafe {
        let (mut tex, mut fb) = (0, 0);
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
        assert_eq!(glGetError(), GL_NO_ERROR, "glTexImage2D(DEPTH_COMPONENT24)");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, attachment, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "attach 0x{attachment:x}");
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(1, &tex);
        st
    }
}

#[test]
fn depth_component24_texture_as_color0_is_incomplete() {
    let _g = context();
    assert_eq!(status_with(GL_COLOR_ATTACHMENT0), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn depth_component24_texture_as_depth_is_complete() {
    let _g = context();
    // a framebuffer with only a depth attachment has no colour: ES 2.0 4.4.5 "missing attachment"
    let st = status_with(GL_DEPTH_ATTACHMENT);
    assert!(st == GL_FRAMEBUFFER_COMPLETE || st == GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT, "0x{st:x}");
}

#[test]
fn depth_component24_texture_as_stencil_is_incomplete() {
    let _g = context();
    assert_eq!(status_with(GL_STENCIL_ATTACHMENT), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}
