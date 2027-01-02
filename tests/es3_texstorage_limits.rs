// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! glTexStorage2D and glTexStorage3D refuse a size past the reported limits,
//! and a cube map that is not square, with GL_INVALID_VALUE (issue #24).
//!
//! The refusal allocates nothing and leaves the texture mutable. The largest
//! size of each limit is still taken, or is GL_OUT_OF_MEMORY. The GC7000 back
//! end runs on a stand-in OSAL that only hands out memory; no GPU runs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texstorage_limits
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/// Allocations the stand-in has made, and the next GPU address it hands out.
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BUMP: AtomicU64 = AtomicU64::new(0x1000);

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    let mut mem = Vec::<u64>::new();
    if mem.try_reserve_exact(size.div_ceil(8)).is_err() {
        return -12;
    }
    mem.resize(size.div_ceil(8), 0);
    let cpu = Box::leak(mem.into_boxed_slice()).as_mut_ptr() as *mut c_void;
    let gpu = heap_base + BUMP.fetch_add((size as u64).div_ceil(4096) * 4096, Ordering::Relaxed);
    ALLOCS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor from p_gpu_alloc; a freed
    // one is cleared (the OSAL contract).
    unsafe {
        let m = &*mem;
        if !m.impl_.is_null() {
            let words = m.size.div_ceil(8);
            drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(m.impl_ as *mut u64, words)));
        }
        *mem = OsalGpuMem::ZERO;
    }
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

fn limit(pname: GLenum) -> GLsizei {
    let mut v = 0;
    // SAFETY: a plain GL call with one writable value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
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

/// glTexStorage2D for a cube (`d` unused), glTexStorage3D for the others.
fn storage(target: GLenum, [w, h, d]: [GLsizei; 3]) {
    // SAFETY: plain GL calls.
    unsafe {
        if target == GL_TEXTURE_CUBE_MAP {
            glTexStorage2D(target, 1, GL_RGBA8, w, h);
        } else {
            glTexStorage3D(target, 1, GL_RGBA8, w, h, d);
        }
    }
}

#[test]
fn texstorage_refuses_sizes_past_the_limits() {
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

    let side = limit(GL_MAX_TEXTURE_SIZE);
    let side3 = limit(GL_MAX_3D_TEXTURE_SIZE);
    let layers = limit(GL_MAX_ARRAY_TEXTURE_LAYERS);
    assert_eq!((side, side3, layers), (4096, 256, 256));

    let refused = [
        (GL_TEXTURE_2D_ARRAY, [side + 1, 1, 1]),
        (GL_TEXTURE_2D_ARRAY, [1, side + 1, 1]),
        (GL_TEXTURE_2D_ARRAY, [1, 1, layers + 1]),
        (GL_TEXTURE_3D, [side3 + 1, 1, 1]),
        (GL_TEXTURE_3D, [1, side3 + 1, 1]),
        (GL_TEXTURE_3D, [1, 1, side3 + 1]),
        (GL_TEXTURE_CUBE_MAP, [2, 1, 0]),
        (GL_TEXTURE_CUBE_MAP, [1, 2, 0]),
        (GL_TEXTURE_CUBE_MAP, [8, 4, 0]),
        (GL_TEXTURE_CUBE_MAP, [side + 1, side + 1, 0]),
    ];
    for (target, size) in refused {
        let what = format!("target 0x{target:x}, {size:?}");
        let name = new_texture(target);
        assert_eq!(error(), GL_NO_ERROR, "{what}: the texture");
        let before = ALLOCS.load(Ordering::Relaxed);
        storage(target, size);
        assert_eq!(error(), GL_INVALID_VALUE, "{what}");
        assert_eq!(ALLOCS.load(Ordering::Relaxed), before, "{what}: the refusal allocated");
        assert_eq!(immutable(target), 0, "{what}: the refused texture");
        /* still mutable: a legal size is taken */
        storage(target, [1, 1, 1]);
        assert_eq!(error(), GL_NO_ERROR, "{what}: 1x1x1 after the refusal");
        assert_eq!(immutable(target), 1, "{what}: 1x1x1 after the refusal");
        // SAFETY: one live name.
        unsafe { glDeleteTextures(1, &name) };
        assert_eq!(error(), GL_NO_ERROR, "{what}: delete");
    }

    let largest = [
        (GL_TEXTURE_2D_ARRAY, [side, 1, 1]),
        (GL_TEXTURE_2D_ARRAY, [1, side, 1]),
        (GL_TEXTURE_2D_ARRAY, [1, 1, layers]),
        (GL_TEXTURE_2D_ARRAY, [side, side, layers]),
        (GL_TEXTURE_3D, [side3, 1, 1]),
        (GL_TEXTURE_3D, [1, side3, 1]),
        (GL_TEXTURE_3D, [1, 1, side3]),
        (GL_TEXTURE_3D, [side3, side3, side3]),
        (GL_TEXTURE_CUBE_MAP, [side, side, 0]),
    ];
    for (target, size) in largest {
        let what = format!("target 0x{target:x}, {size:?}");
        let name = new_texture(target);
        storage(target, size);
        let e = error();
        assert!(e == GL_NO_ERROR || e == GL_OUT_OF_MEMORY, "{what}: error 0x{e:x}");
        assert_eq!(immutable(target), GLint::from(e == GL_NO_ERROR), "{what}");
        // SAFETY: one live name.
        unsafe { glDeleteTextures(1, &name) };
        assert_eq!(error(), GL_NO_ERROR, "{what}: delete");
    }

    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
}
