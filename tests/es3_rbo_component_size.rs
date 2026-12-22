// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P, BXS-4-64): a renderbuffer of every colour-renderable ES 3.0
//! format reports the component sizes of its own internal format
//! (dEQP-GLES3 state_query.rbo.renderbuffer_component_size_color,
//! es3fRboStateQueryTests.cpp; rule file
//! tools/cts/am62p-gles3-families/gl-rbo-component-size.txt, #313).
//!
//! The case failed on the AM62P because GL_RGB10_A2 was stored as RGBA8 and
//! answered 8/8/8/8 (fixed by de7c1c099, which also holds the surface's
//! draw and read-back in tests/pvr_rgb10a2_rb.rs). This test holds the whole
//! list the case walks: RED/GREEN/BLUE/ALPHA/DEPTH/STENCIL sizes of each
//! format, on the renderbuffer and on its attachment, so no other format
//! answers its storage bits instead of its own.
//!
//! HOST-ONLY: nothing is drawn.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_rbo_component_size
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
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
    name: c"pvr-rbo-component-size".as_ptr() as *const c_char,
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

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

/// (format, red, green, blue, alpha): es3fRboStateQueryTests.cpp's colour list.
const FORMATS: &[(GLenum, GLint, GLint, GLint, GLint)] = &[
    (GL_RGBA4, 4, 4, 4, 4),
    (GL_RGB5_A1, 5, 5, 5, 1),
    (GL_RGB565, 5, 6, 5, 0),
    (GL_R8, 8, 0, 0, 0),
    (GL_RG8, 8, 8, 0, 0),
    (GL_RGB8, 8, 8, 8, 0),
    (GL_RGBA8, 8, 8, 8, 8),
    (GL_SRGB8_ALPHA8, 8, 8, 8, 8),
    (GL_RGB10_A2, 10, 10, 10, 2),
    (GL_RGB10_A2UI, 10, 10, 10, 2),
    (GL_R8I, 8, 0, 0, 0),
    (GL_R8UI, 8, 0, 0, 0),
    (GL_R16I, 16, 0, 0, 0),
    (GL_R16UI, 16, 0, 0, 0),
    (GL_R32I, 32, 0, 0, 0),
    (GL_R32UI, 32, 0, 0, 0),
    (GL_RG8I, 8, 8, 0, 0),
    (GL_RG8UI, 8, 8, 0, 0),
    (GL_RG16I, 16, 16, 0, 0),
    (GL_RG16UI, 16, 16, 0, 0),
    (GL_RG32I, 32, 32, 0, 0),
    (GL_RG32UI, 32, 32, 0, 0),
    (GL_RGBA8I, 8, 8, 8, 8),
    (GL_RGBA8UI, 8, 8, 8, 8),
    (GL_RGBA16I, 16, 16, 16, 16),
    (GL_RGBA16UI, 16, 16, 16, 16),
    (GL_RGBA32I, 32, 32, 32, 32),
    (GL_RGBA32UI, 32, 32, 32, 32),
];

/// Every colour format answers at least its own component sizes (a format
/// stored wider, as RGBA4 in RGBA8, is legal; fewer bits are not) and no depth or
/// stencil, on the renderbuffer and on the attachment.
#[test]
fn every_colour_format_reports_its_own_sizes() {
    let _g = context();
    let mut bad = Vec::new();
    for &(fmt, r, g, b, a) in FORMATS {
        // SAFETY: room for one name each; plain GL calls.
        unsafe {
            let (mut fb, mut rb) = (0, 0);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, fmt, 4, 4);
            if glGetError() != GL_NO_ERROR {
                bad.push(format!("{fmt:#x}: glRenderbufferStorage failed"));
                continue;
            }
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            let rbq = |p| {
                let mut v = -1;
                glGetRenderbufferParameteriv(GL_RENDERBUFFER, p, &mut v);
                v
            };
            let atq = |p| {
                let mut v = -1;
                glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, p, &mut v);
                v
            };
            let want = [r, g, b, a, 0, 0];
            let got_rb = [
                rbq(GL_RENDERBUFFER_RED_SIZE),
                rbq(GL_RENDERBUFFER_GREEN_SIZE),
                rbq(GL_RENDERBUFFER_BLUE_SIZE),
                rbq(GL_RENDERBUFFER_ALPHA_SIZE),
                rbq(GL_RENDERBUFFER_DEPTH_SIZE),
                rbq(GL_RENDERBUFFER_STENCIL_SIZE),
            ];
            let got_at = [
                atq(GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE),
                atq(GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE),
                atq(GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE),
                atq(GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE),
            ];
            if (0..4).any(|i| got_rb[i] < want[i]) || got_rb[4..] != [0, 0] {
                bad.push(format!("{fmt:#x}: renderbuffer sizes {got_rb:?}, want at least {want:?}"));
            }
            if (0..4).any(|i| got_at[i] < want[i]) {
                bad.push(format!("{fmt:#x}: attachment sizes {got_at:?}, want at least {:?}", &want[..4]));
            }
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glDeleteRenderbuffers(1, &rb);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
