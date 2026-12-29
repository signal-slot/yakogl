// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_MAX_SAMPLES of the V3D build through all four getters (plan #339, RC8,
//! dEQP-GLES3.functional.state_query.integers.max_samples_*). The back end is
//! the real V3D table (`yakogl_backend_v3d`), so the answer is what the
//! board image reports: 4 with the `msaa-fbo` feature (ES 3.0 requires at
//! least 4). The table is stood in for (the real one needs the C driver). glGetIntegerv, glGetInteger64v, glGetFloatv and
//! glGetBooleanv must answer the same value (the reTerminal slice
//! 2026-12-22-reterminal-gles3-1496ad6a-sq, built without `msaa-fbo`, failed
//! the getfloat and getinteger64 forms only because 1 < 4 there).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_v3d_state_query
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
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

/// The V3D table's `max_samples` (src/v3d/backend.rs, checked below against
/// the source: the real table needs the C driver, which a host test of the GL
/// core does not link) with every hook the GL query does not reach left off.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-msaa-v3d-state-query".as_ptr() as *const core::ffi::c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: None,
    flush: None,
    finish: None,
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
    max_samples: 4,
    max_index_size: 0,
};

/// The V3D back end table keeps 4 behind `msaa-fbo` and 0 without it.
#[test]
fn the_v3d_table_reports_4_with_msaa_fbo() {
    let src = include_str!("../src/v3d/backend.rs");
    assert!(
        src.contains("#[cfg(feature = \"msaa-fbo\")]\n    max_samples: 4,"),
        "the V3D table no longer says max_samples: 4 under msaa-fbo"
    );
}

static LIBRARY: Mutex<()> = Mutex::new(());
static CONTEXT: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let guard = LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    CONTEXT.call_once(|| {
        // SAFETY: both tables are statics, and the guard above is held.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    guard
}

const EXPECT: i64 = 4;

#[test]
fn max_samples_is_the_same_through_every_getter() {
    let _g = context();
    // SAFETY: plain GL calls into buffers that hold one value.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        let mut i: GLint = -1;
        let mut i64v: GLint64 = -1;
        let mut f: GLfloat = -1.0;
        let mut b: GLboolean = 9;
        glGetIntegerv(GL_MAX_SAMPLES, &mut i);
        glGetInteger64v(GL_MAX_SAMPLES, &mut i64v);
        glGetFloatv(GL_MAX_SAMPLES, &mut f);
        glGetBooleanv(GL_MAX_SAMPLES, &mut b);
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(i as i64, EXPECT, "glGetIntegerv");
        assert_eq!(i64v, EXPECT, "glGetInteger64v");
        assert_eq!(f as i64, EXPECT, "glGetFloatv");
        assert_eq!(b, GL_TRUE_B, "glGetBooleanv");
    }
}

/// dEQP's check: at least 4 with multisampled framebuffers on.
#[test]
fn max_samples_is_at_least_4_with_msaa_fbo() {
    let _g = context();
    // SAFETY: as above.
    unsafe {
        let mut i64v: GLint64 = 0;
        let mut f: GLfloat = 0.0;
        glGetInteger64v(GL_MAX_SAMPLES, &mut i64v);
        glGetFloatv(GL_MAX_SAMPLES, &mut f);
        assert!(i64v >= 4 && f >= 4.0, "{i64v} {f}");
    }
}
