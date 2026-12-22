// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): glGetRenderbufferParameteriv answers each colour format's
//! own RED/GREEN/BLUE/ALPHA_SIZE, at least the bits dEQP-GLES3
//! `state_query.rbo.renderbuffer_component_size_color` asks for
//! (es3fRboStateQueryTests.cpp; family gl-rbo-component-size,
//! tools/cts/am62p-gles3-families/; issue #313).
//!
//! The case makes a renderbuffer of every colour-renderable format and wants
//! each channel's size to be at least the format's. The AM62P failed it with
//! "got invalid value": its slice ran 637c0dd5 (2026-11-21), where the
//! PowerVR build held GL_RGB10_A2 as RGBA8 and answered 8/8/8/8 where dEQP
//! wants 10/10/10/2. de7c1c099 (2026-11-30) gave the PowerVR the RGB10A2
//! surface (`PVR_SAMPLED_TEXFMTS` holds the class, so `rgb10a2_surface` is
//! true). This file pins the answers of the PowerVR build for every format of
//! the case; at 637c0dd5 all three tests fail, on main they pass.
//!
//! HOST-ONLY: nothing was drawn on the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_rbo_component_size
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code, unused_imports)]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::{glFinish, glGetError, glGetIntegerv};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and backend that make one --- */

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
    name: c"es3-rbo-component-size".as_ptr() as *const c_char,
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
            backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        glFinish();
    }
    while err() != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const N: GLsizei = 4;
const RB_SIZES: [GLenum; 4] =
    [GL_RENDERBUFFER_RED_SIZE, GL_RENDERBUFFER_GREEN_SIZE, GL_RENDERBUFFER_BLUE_SIZE, GL_RENDERBUFFER_ALPHA_SIZE];

fn rb_param(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one integer.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "renderbuffer pname {pname:#x}");
    v
}

/// The colour formats of the dEQP case and the bits each channel needs.
const FORMATS: [(GLenum, [GLint; 4], &str); 24] = [
    (GL_R8, [8, 0, 0, 0], "R8"),
    (GL_RG8, [8, 8, 0, 0], "RG8"),
    (GL_RGB8, [8, 8, 8, 0], "RGB8"),
    (GL_RGB565, [5, 6, 5, 0], "RGB565"),
    (GL_RGBA4, [4, 4, 4, 4], "RGBA4"),
    (GL_RGB5_A1, [5, 5, 5, 1], "RGB5_A1"),
    (GL_RGBA8, [8, 8, 8, 8], "RGBA8"),
    (GL_RGB10_A2, [10, 10, 10, 2], "RGB10_A2"),
    (GL_RGB10_A2UI, [10, 10, 10, 2], "RGB10_A2UI"),
    (GL_SRGB8_ALPHA8, [8, 8, 8, 8], "SRGB8_ALPHA8"),
    (GL_R8I, [8, 0, 0, 0], "R8I"),
    (GL_R8UI, [8, 0, 0, 0], "R8UI"),
    (GL_R16I, [16, 0, 0, 0], "R16I"),
    (GL_R16UI, [16, 0, 0, 0], "R16UI"),
    (GL_R32I, [32, 0, 0, 0], "R32I"),
    (GL_R32UI, [32, 0, 0, 0], "R32UI"),
    (GL_RG8I, [8, 8, 0, 0], "RG8I"),
    (GL_RG8UI, [8, 8, 0, 0], "RG8UI"),
    (GL_RG16I, [16, 16, 0, 0], "RG16I"),
    (GL_RG16UI, [16, 16, 0, 0], "RG16UI"),
    (GL_RG32I, [32, 32, 0, 0], "RG32I"),
    (GL_RG32UI, [32, 32, 0, 0], "RG32UI"),
    (GL_RGBA8I, [8, 8, 8, 8], "RGBA8I"),
    (GL_RGBA8UI, [8, 8, 8, 8], "RGBA8UI"),
];
const FORMATS_WIDE: [(GLenum, [GLint; 4], &str); 4] = [
    (GL_RGBA16I, [16, 16, 16, 16], "RGBA16I"),
    (GL_RGBA16UI, [16, 16, 16, 16], "RGBA16UI"),
    (GL_RGBA32I, [32, 32, 32, 32], "RGBA32I"),
    (GL_RGBA32UI, [32, 32, 32, 32], "RGBA32UI"),
];

#[test]
fn the_rgb10a2_class_is_sampled_and_drawable() {
    let _g = context();
    assert_ne!(backend::PVR_SAMPLED_TEXFMTS & backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGB10A2), 0);
    assert!(backend::rt_format_drawable(backend::GLES_SURF_RGB10_A2));
}

#[test]
fn every_colour_renderbuffer_answers_at_least_its_formats_bits() {
    let _g = context();
    let mut bad = Vec::new();
    for (fmt, want, name) in FORMATS.iter().chain(FORMATS_WIDE.iter()) {
        let mut rb = 0;
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *fmt, N, N);
        }
        assert_eq!(err(), GL_NO_ERROR, "{name} storage");
        for (i, p) in RB_SIZES.iter().enumerate() {
            let got = rb_param(*p);
            if got < want[i] {
                bad.push(format!("{name} channel {i}: {got} < {}", want[i]));
            }
        }
        // SAFETY: plain GL calls.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            glDeleteRenderbuffers(1, &rb);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// RGB10_A2's own widths are the ones asked for, not the RGBA8 it could fall
/// back to (exact, since the surface is stored 10/10/10/2).
#[test]
fn rgb10a2_is_stored_10_10_10_2() {
    let _g = context();
    let mut rb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB10_A2, N, N);
    }
    let got: Vec<GLint> = RB_SIZES.iter().map(|p| rb_param(*p)).collect();
    assert_eq!(got, [10, 10, 10, 2]);
}
