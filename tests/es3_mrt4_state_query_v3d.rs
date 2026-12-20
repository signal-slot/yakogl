// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D four-target state queries in every getter form (rc14-statequery-test,
//! plan #505; RC14 of docs/es3-cts-failures.md, the dEQP-GLES3 state_query
//! rows). With `v3d_debug_set_draw_targets(4)`, GL_MAX_DRAW_BUFFERS and
//! GL_MAX_COLOR_ATTACHMENTS read 4 through glGetIntegerv, glGetFloatv,
//! glGetInteger64v and glGetBooleanv; GL_DRAW_BUFFER0..3 read their defaults
//! and the values glDrawBuffers set on an FBO with four colour attachments;
//! GL_DRAW_BUFFER4 is GL_INVALID_ENUM. With the knob off (0 = the build's
//! default) the same getters agree with `backend::draw_targets()`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_state_query_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "test-knobs",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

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
    name: c"es3-mrt4-state-query-v3d".as_ptr() as *const c_char,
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

/// A context whose back end answers `targets` draw targets (0 = the build's own).
fn context(targets: i32) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::v3d::debug::v3d_debug_set_draw_targets(targets);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    while err() != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -777;
    // SAFETY: one int.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetIntegerv {pname:#x}");
    v
}

/// The four forms of one query; each must read `want`.
fn all_forms(pname: GLenum, want: i32, what: &str) {
    assert_eq!(geti(pname), want, "{what}: glGetIntegerv");
    let mut f: GLfloat = -777.0;
    let mut i64v: GLint64 = -777;
    let mut b: GLboolean = 99;
    // SAFETY: one value each.
    unsafe {
        glGetFloatv(pname, &mut f);
        assert_eq!(err(), GL_NO_ERROR, "{what}: glGetFloatv error");
        glGetInteger64v(pname, &mut i64v);
        assert_eq!(err(), GL_NO_ERROR, "{what}: glGetInteger64v error");
        glGetBooleanv(pname, &mut b);
        assert_eq!(err(), GL_NO_ERROR, "{what}: glGetBooleanv error");
    }
    assert_eq!(f, want as f32, "{what}: glGetFloatv");
    assert_eq!(i64v, i64::from(want), "{what}: glGetInteger64v");
    assert_eq!(u32::from(b), if want != 0 { GL_TRUE } else { GL_FALSE }, "{what}: glGetBooleanv");
}

const DB: [GLenum; 4] = [GL_DRAW_BUFFER0, GL_DRAW_BUFFER1, GL_DRAW_BUFFER2, GL_DRAW_BUFFER3];
const ATT: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

#[test]
fn limits_read_four_in_every_getter_form() {
    let _g = context(4);
    assert_eq!(backend::draw_targets(), 4);
    all_forms(GL_MAX_DRAW_BUFFERS, 4, "GL_MAX_DRAW_BUFFERS");
    all_forms(GL_MAX_COLOR_ATTACHMENTS, 4, "GL_MAX_COLOR_ATTACHMENTS");
}

#[test]
fn limits_knob_off_agree_with_draw_targets() {
    let _g = context(0);
    let n = backend::draw_targets() as i32;
    all_forms(GL_MAX_DRAW_BUFFERS, n, "GL_MAX_DRAW_BUFFERS");
    all_forms(GL_MAX_COLOR_ATTACHMENTS, n, "GL_MAX_COLOR_ATTACHMENTS");
}

#[test]
fn draw_buffer_defaults_and_set_values() {
    let _g = context(4);
    /* the default framebuffer: GL_BACK, then GL_NONE */
    assert_eq!(geti(GL_DRAW_BUFFER0), GL_BACK as i32);
    for p in &DB[1..] {
        assert_eq!(geti(*p), GL_NONE as i32, "default framebuffer {p:#x}");
    }
    /* an FBO with four colour attachments: attachment 0, then GL_NONE */
    let mut fb = 0;
    let mut rbs = [0; 4];
    // SAFETY: plain GL calls on names this test makes and deletes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(4, rbs.as_mut_ptr());
        for (i, rb) in rbs.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, *rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, ATT[i], GL_RENDERBUFFER, *rb);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "setup");
    assert_eq!(geti(GL_DRAW_BUFFER0), GL_COLOR_ATTACHMENT0 as i32);
    for p in &DB[1..] {
        assert_eq!(geti(*p), GL_NONE as i32, "FBO default {p:#x}");
    }
    /* all four set */
    // SAFETY: the list is four long.
    unsafe { glDrawBuffers(4, ATT.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    for i in 0..4 {
        assert_eq!(geti(DB[i]), ATT[i] as i32, "set {i}");
        all_forms(DB[i], ATT[i] as i32, "GL_DRAW_BUFFERi set");
    }
    /* a list with gaps */
    let gaps = [GL_NONE, GL_COLOR_ATTACHMENT1, GL_NONE, GL_COLOR_ATTACHMENT3];
    // SAFETY: the list is four long.
    unsafe { glDrawBuffers(4, gaps.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    for i in 0..4 {
        assert_eq!(geti(DB[i]), gaps[i] as i32, "gaps {i}");
    }
    /* GL_DRAW_BUFFER4 is not a name at four targets */
    let mut v = -777;
    // SAFETY: one int.
    unsafe { glGetIntegerv(GL_DRAW_BUFFER0 + 4, &mut v) };
    assert_eq!(err(), GL_INVALID_ENUM);
    assert_eq!(v, -777);
    // SAFETY: names made above.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(4, rbs.as_ptr());
    }
}
