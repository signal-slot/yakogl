// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! State queries of the V3D's four draw targets (plan #505, RC14, the
//! dEQP-GLES3 `state_query` rows) in every getter form, with the test-knobs
//! knob `v3d_debug_set_draw_targets(4)` on. tests/v3d_draw_targets_knob.rs
//! covers the integer getter; this file adds glGetFloatv, glGetInteger64v and
//! glGetBooleanv for GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS, and
//! GL_DRAW_BUFFER0..3 (defaults, and the values glDrawBuffers sets on an FBO
//! with four colour attachments); GL_DRAW_BUFFER4 is GL_INVALID_ENUM. With
//! the knob off the getters agree with `backend::draw_targets()`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_state_query_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs

#![cfg(all(feature = "host-test", feature = "gpu-v3d", feature = "test-knobs", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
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
    name: c"v3d-mrt4-state-query".as_ptr() as *const c_char,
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
    max_samples: 0,
    max_index_size: 0,
};

use yakogl::v3d::debug::v3d_debug_set_draw_targets as set_targets;

static LOCK: Mutex<()> = Mutex::new(());
static INIT: Once = Once::new();

/// Serialises the tests (the knob and the context are process-global) and
/// makes the context once; the knob is left at the build's default.
fn setup() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    INIT.call_once(|| {
        // SAFETY: statics; the lock above serialises every user.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    set_targets(0);
    g
}

fn clear_errors() {
    // SAFETY: plain GL call.
    unsafe { while glGetError() != GL_NO_ERROR {} }
}

/// Reads `pname` through all four getters, each without a GL error, and
/// returns (int, int64, float, boolean).
fn get_all(pname: GLenum) -> (GLint, GLint64, GLfloat, GLboolean) {
    let (mut i, mut l, mut f, mut b) = (-777 as GLint, -777 as GLint64, -777.0 as GLfloat, 2 as GLboolean);
    clear_errors();
    // SAFETY: one value out each.
    unsafe {
        glGetIntegerv(pname, &mut i);
        assert_eq!(glGetError(), GL_NO_ERROR, "glGetIntegerv {pname:#x}");
        glGetInteger64v(pname, &mut l);
        assert_eq!(glGetError(), GL_NO_ERROR, "glGetInteger64v {pname:#x}");
        glGetFloatv(pname, &mut f);
        assert_eq!(glGetError(), GL_NO_ERROR, "glGetFloatv {pname:#x}");
        glGetBooleanv(pname, &mut b);
        assert_eq!(glGetError(), GL_NO_ERROR, "glGetBooleanv {pname:#x}");
    }
    (i, l, f, b)
}

fn expect_count(pname: GLenum, n: i32) {
    let (i, l, f, b) = get_all(pname);
    assert_eq!(i, n, "int {pname:#x}");
    assert_eq!(l, n as i64, "int64 {pname:#x}");
    assert_eq!(f, n as f32, "float {pname:#x}");
    assert_eq!(b as u32, if n != 0 { GL_TRUE } else { GL_FALSE }, "boolean {pname:#x}");
}

#[test]
fn four_targets_read_four_in_every_getter_form() {
    let _g = setup();
    set_targets(4);
    assert_eq!(backend::draw_targets(), 4);
    expect_count(GL_MAX_DRAW_BUFFERS, 4);
    expect_count(GL_MAX_COLOR_ATTACHMENTS, 4);
    set_targets(0);
}

#[test]
fn knob_off_getters_agree_with_draw_targets() {
    let _g = setup();
    let n = backend::draw_targets() as i32;
    assert_eq!(n, backend::DRAW_TARGETS as i32);
    expect_count(GL_MAX_DRAW_BUFFERS, n);
    expect_count(GL_MAX_COLOR_ATTACHMENTS, n);
}

#[test]
fn draw_buffer_queries_on_a_four_attachment_fbo() {
    let _g = setup();
    set_targets(4);
    let mut fbo: GLuint = 0;
    let mut tex = [0 as GLuint; 4];
    // SAFETY: plain GL calls on objects made here.
    unsafe {
        /* the default framebuffer: DRAW_BUFFER0 is GL_BACK, the rest GL_NONE */
        let (i, l, f, _) = get_all(GL_DRAW_BUFFER0);
        assert_eq!((i, l, f as i32), (GL_BACK as i32, GL_BACK as i64, GL_BACK as i32), "default DRAW_BUFFER0");
        for k in 1..4 {
            let (i, l, f, _) = get_all(GL_DRAW_BUFFER0 + k);
            assert_eq!((i, l, f as i32), (GL_NONE as i32, 0, 0), "default DRAW_BUFFER{k}");
        }

        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glGenTextures(4, tex.as_mut_ptr());
        for k in 0..4u32 {
            glBindTexture(GL_TEXTURE_2D, tex[k as usize]);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k, GL_TEXTURE_2D, tex[k as usize], 0);
        }
        assert_eq!(glGetError(), GL_NO_ERROR);

        /* a new FBO: DRAW_BUFFER0 is COLOR_ATTACHMENT0, the rest GL_NONE */
        let (i, ..) = get_all(GL_DRAW_BUFFER0);
        assert_eq!(i, GL_COLOR_ATTACHMENT0 as i32);
        for k in 1..4 {
            assert_eq!(get_all(GL_DRAW_BUFFER0 + k).0, GL_NONE as i32, "fbo default DRAW_BUFFER{k}");
        }

        /* all four, then a permutation with a hole */
        for bufs in [
            [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3],
            [GL_NONE, GL_COLOR_ATTACHMENT1, GL_NONE, GL_COLOR_ATTACHMENT3],
        ] {
            glDrawBuffers(4, bufs.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR);
            for (k, want) in bufs.iter().enumerate() {
                let (i, l, f, _) = get_all(GL_DRAW_BUFFER0 + k as u32);
                assert_eq!((i, l, f as i64), (*want as i32, *want as i64, *want as i64), "DRAW_BUFFER{k}");
            }
        }

        /* there is no fifth */
        clear_errors();
        let mut v: GLint = -777;
        glGetIntegerv(GL_DRAW_BUFFER0 + 4, &mut v);
        assert_eq!(glGetError(), GL_INVALID_ENUM);
        let mut v64: GLint64 = -777;
        glGetInteger64v(GL_DRAW_BUFFER0 + 4, &mut v64);
        assert_eq!(glGetError(), GL_INVALID_ENUM);
        let mut vf: GLfloat = -777.0;
        glGetFloatv(GL_DRAW_BUFFER0 + 4, &mut vf);
        assert_eq!(glGetError(), GL_INVALID_ENUM);
        let mut vb: GLboolean = 2;
        glGetBooleanv(GL_DRAW_BUFFER0 + 4, &mut vb);
        assert_eq!(glGetError(), GL_INVALID_ENUM);

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(4, tex.as_ptr());
    }
    set_targets(0);
}
