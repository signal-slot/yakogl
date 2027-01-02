// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexStorage3D refuses a depth or depth-stencil format for GL_TEXTURE_3D
//! with GL_INVALID_OPERATION, as glTexImage3D does: ES 3.0.6 3.8.3 allows
//! those formats on 2D, 2D array and cube map targets only (issue #24).
//!
//! The refusal allocates nothing and leaves the texture mutable, and
//! GL_TEXTURE_2D_ARRAY still takes the same formats. The GC7000 back end runs
//! on a stand-in OSAL that only hands out memory; no GPU runs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texstorage3d_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/// Allocations the stand-in has made, and the bytes it has handed out.
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BUMP: AtomicU64 = AtomicU64::new(0x1000);

/// The memory is leaked: the test is one short process.
unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    let gpu = heap_base + BUMP.fetch_add((size as u64).div_ceil(4096) * 4096, Ordering::Relaxed);
    ALLOCS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    1
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    1
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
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

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

fn immutable(target: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: a plain GL call with one writable value.
    unsafe { glGetTexParameteriv(target, GL_TEXTURE_IMMUTABLE_FORMAT, &mut v) };
    v
}

#[test]
fn a_3d_texture_takes_no_depth_format() {
    // SAFETY: the only test of this process; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };

    for format in
        [GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT32F, GL_DEPTH24_STENCIL8, GL_DEPTH32F_STENCIL8]
    {
        let volume = new_texture(GL_TEXTURE_3D);
        assert_eq!(error(), GL_NO_ERROR, "0x{format:x}: the 3D texture");
        let before = ALLOCS.load(Ordering::Relaxed);
        // SAFETY: a plain GL call.
        unsafe { glTexStorage3D(GL_TEXTURE_3D, 1, format, 4, 4, 4) };
        assert_eq!(error(), GL_INVALID_OPERATION, "0x{format:x} on GL_TEXTURE_3D");
        assert_eq!(ALLOCS.load(Ordering::Relaxed), before, "0x{format:x}: the refusal allocated");
        assert_eq!(immutable(GL_TEXTURE_3D), 0, "0x{format:x}: the refused texture");
        /* still mutable: immutable storage of a colour format is taken */
        // SAFETY: a plain GL call.
        unsafe { glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4, 4) };
        assert_eq!(error(), GL_NO_ERROR, "0x{format:x}: GL_RGBA8 after the refusal");
        assert_eq!(immutable(GL_TEXTURE_3D), 1, "0x{format:x}: GL_RGBA8 after the refusal");

        let array = new_texture(GL_TEXTURE_2D_ARRAY);
        // SAFETY: a plain GL call.
        unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, format, 4, 4, 4) };
        assert_eq!(error(), GL_NO_ERROR, "0x{format:x} on GL_TEXTURE_2D_ARRAY");
        assert_eq!(immutable(GL_TEXTURE_2D_ARRAY), 1, "0x{format:x} on GL_TEXTURE_2D_ARRAY");

        // SAFETY: two live names.
        unsafe { glDeleteTextures(2, [volume, array].as_ptr()) };
        assert_eq!(error(), GL_NO_ERROR, "0x{format:x}: delete");
    }

    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
}
