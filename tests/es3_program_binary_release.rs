// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 program binaries (G7): a released share group leaves no program
//! binary for the next group (docs/notes/es3-program-binary.md).
//!
//! `glLinkProgram` keeps a binary per program slot of a share group in a
//! store that is not part of the group's objects. The last context of a
//! group releases the group (`group_release_with`), and the next group to
//! take the index starts with objects all zero: a program of the same name
//! and slot, not linked yet, must not see the previous group's binary.
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_program_binary_release
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_program_binary_release
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_program_binary_release
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d")
))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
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
    name: c"es3-program-binary-release".as_ptr() as *const c_char,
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\n\
    void main() { gl_Position = a_position; }\n";
const FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 o_fragColor;\n\
    void main() { o_fragColor = vec4(1.0); }\n";

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// A program with both stages attached, not linked.
fn attach() -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        p
    }
}

fn length(p: GLuint) -> GLint {
    let mut v = i32::MIN;
    // SAFETY: room for one value.
    unsafe { glGetProgramiv(p, GL_PROGRAM_BINARY_LENGTH, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

#[test]
fn a_released_group_leaves_no_binary_for_the_next_group() {
    // SAFETY: one test in this binary; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;

        /* group A: a linked program whose binary is read (kept at link) */
        let a = context::gl_context_create(16, 16);
        assert!(!a.is_null());
        let group = (*a).group;
        let p = attach();
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        let n = length(p);
        assert!(n > 0, "a linked program has a binary");
        let mut buf = vec![0u8; n as usize];
        let (mut written, mut fmt) = (0, 0);
        glGetProgramBinary(p, n, &mut written, &mut fmt, buf.as_mut_ptr().cast());
        assert_eq!((err(), written), (GL_NO_ERROR, n));
        assert!(yakogl::gl::program_binary_kept_for(group, p), "the link kept its binary");

        /* its only context goes: the group is released */
        context::gl_context_destroy(a);

        /* group B takes the index; its first program has the same name */
        let b = context::gl_context_create(16, 16);
        assert!(!b.is_null());
        assert_eq!((*b).group, group, "the released index is reused");
        let q = attach();
        assert_eq!(q, p, "the same name and slot");
        assert!(!yakogl::gl::program_binary_kept_for(group, q), "no binary kept for the new group");
        assert_eq!(length(q), 0, "an unlinked program has no binary length");
        let (mut written, mut fmt) = (7, 0);
        glGetProgramBinary(q, n, &mut written, &mut fmt, buf.as_mut_ptr().cast());
        assert_eq!((err(), written), (GL_INVALID_OPERATION, 0));
        context::gl_context_destroy(b);
    }
}
