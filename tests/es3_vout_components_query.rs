// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_MAX_VERTEX_OUTPUT_COMPONENTS read as float and as 64-bit integer on the
//! PowerVR build (AM62P): 64, ES 3.0's minimum, the same as glGetIntegerv.
//!
//! dEQP's state_query.integers.max_vertex_output_components_{getfloat,
//! getinteger64} read the value in every query type and fail it below 64
//! ("Got invalid float value" / "Got invalid integer value"). The AM62P slices
//! (637c0dd5, ef9ea6ad) were built before f26a3471a, which raised the PowerVR
//! from MAX_VARYING_VECTORS * 4 = 60 to 64 (tests/es3_pvr_vout64.rs pins the
//! draw side). All query types read src/gl/context.rs
//! `MAX_VERTEX_OUTPUT_COMPONENTS`, so this pins the float and int64 paths and
//! their agreement with the integer one. Issue #313.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_vout_components_query
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use yakogl::backend::{GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-vout-components-query".as_ptr() as *const c_char,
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
    /* what each GPU's own table says (the stand-in cannot link the PowerVR
     * table itself: it pulls in the driver's C generators): the PowerVR
     * draws and resolves a 4x framebuffer (src/pvr/backend.rs
     * `yakogl_backend_pvr`, tests/pvr_msaa_rb.rs), the others keep 0 */
    max_samples: if cfg!(feature = "gpu-powervr") { 4 } else { 0 },
    /* every GPU's table takes u32 indices (src/pvr/backend.rs,
     * src/vivante/backend.rs, src/v3d/backend.rs, src/mali/backend.rs
     * `max_index_size`), so MAX_ELEMENT_INDEX is ES 3.0's 2^24 - 1 */
    max_index_size: 4,
};

static LIBRARY: std::sync::Mutex<()> = std::sync::Mutex::new(());
static CONTEXT: std::sync::Once = std::sync::Once::new();

/// The context, made once; the guard keeps the tests of this file off the
/// library (single-threaded by contract) one at a time.
fn context() -> std::sync::MutexGuard<'static, ()> {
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

fn geti(pname: GLenum) -> GLint {
    let mut v = [i32::MIN; 4];
    // SAFETY: room for the four values the widest pname returns.
    unsafe { glGetIntegerv(pname, v.as_mut_ptr()) };
    assert_ne!(v[0], i32::MIN, "glGetIntegerv(0x{pname:x}) wrote nothing");
    v[0]
}

fn geti64(pname: GLenum) -> i64 {
    let mut v = [i64::MIN; 4];
    // SAFETY: as above.
    unsafe { glGetInteger64v(pname, v.as_mut_ptr()) };
    assert_ne!(v[0], i64::MIN, "glGetInteger64v(0x{pname:x}) wrote nothing");
    v[0]
}

#[test]
fn vertex_output_components_agree_across_query_types() {
    let _g = context();
    let i = geti(GL_MAX_VERTEX_OUTPUT_COMPONENTS);
    assert_eq!(i, 64);
    let mut f = [f32::NAN; 4];
    // SAFETY: room for four values.
    unsafe { glGetFloatv(GL_MAX_VERTEX_OUTPUT_COMPONENTS, f.as_mut_ptr()) };
    assert_eq!(f[0], 64.0);
    assert_eq!(geti64(GL_MAX_VERTEX_OUTPUT_COMPONENTS), 64);
    // SAFETY: as above.
    assert_eq!(unsafe { glGetError() }, 0);
}
