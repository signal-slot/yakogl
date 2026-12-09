// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The last release of a share group forgets the program binaries it kept
//! (G7; `group_release_with` calls `program_binary::forget` for every program
//! slot). Without it the heap block `glLinkProgram` kept stays in the store,
//! and a later group that reuses the index sees the old binary under a
//! program name it has not linked: `GL_PROGRAM_BINARY_LENGTH` is not 0 and
//! `glGetProgramBinary` returns the old bytes instead of `GL_INVALID_OPERATION`.
//!
//! Not in a `report-es2` build: ES 2.0 has no program binaries.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_program_binary_release
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_program_binary_release
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_program_binary_release
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d")
))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host (the rig of es3_program_binary_hint.rs) -------- */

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
    name: c"es3-program-binary".as_ptr() as *const c_char,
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

static LOCK: Mutex<()> = Mutex::new(());

const VS: &str = "#version 300 es\nin highp vec4 a_position;\n\
    void main() { gl_Position = a_position; }\n";
const FS: &str = "#version 300 es\nlayout(location = 0) out mediump vec4 o_fragColor;\n\
    void main() { o_fragColor = vec4(1.0); }\n";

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

/// glibc's `mallinfo2` (this test runs where it is): bytes in malloc'd blocks now. The kept binary is a
/// plain heap block (`util::malloc`), and no GL call of a fresh group can
/// show it: `linked` is false again, so every answer is already 0 (the
/// group's reset clears it). What the missing `forget` costs is the block,
/// held until a program of that slot links again.
#[repr(C)]
struct MallInfo2 {
    f: [usize; 10],
}
extern "C" {
    fn mallinfo2() -> MallInfo2;
}
fn heap_in_use() -> usize {
    // SAFETY: plain libc query.
    unsafe { mallinfo2() }.f[7]
}

fn util_malloc(n: usize) -> *mut c_void {
    extern "C" {
        fn malloc(n: usize) -> *mut c_void;
    }
    // SAFETY: plain libc call.
    unsafe { malloc(n) }
}
fn util_free(p: *mut c_void) {
    extern "C" {
        fn free(p: *mut c_void);
    }
    // SAFETY: a block util_malloc returned, freed once.
    unsafe { free(p) }
}

fn length(p: GLuint) -> GLint {
    let mut v = i32::MIN;
    // SAFETY: room for one value.
    unsafe { glGetProgramiv(p, GL_PROGRAM_BINARY_LENGTH, &mut v) };
    v
}

/// One context with one linked program, then the context goes (its group is
/// released): the bytes that going frees. When `delete_first` the program is
/// deleted before, which forgets its binary the way `glDeleteProgram` always
/// did, so the release has that much less to free.
fn cycle(delete_first: bool) -> (isize, GLuint, u8) {
    // SAFETY: the tables are statics; the caller holds LOCK.
    unsafe {
        let c = context::gl_context_create(16, 16);
        assert!(!c.is_null());
        let group = (*c).group;
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        assert_eq!(glGetError(), GL_NO_ERROR);
        let len = length(p) as usize;
        assert!(len > 0, "the link keeps a binary");
        if delete_first {
            glDeleteProgram(p);
        }
        /* its context is the group's only holder: the group is released */
        /* glibc keeps freed small blocks in a per-thread cache that its
         * counters still call in use: fill the cache for the binary's size
         * class, so that the next free of one goes to the heap, where
         * `mallinfo2` sees it */
        assert!(len <= 1000, "the binary is too big for the thread cache");
        let held: Vec<_> = (0..16).map(|_| util_malloc(len)).collect();
        held.into_iter().for_each(|b| util_free(b));
        let before = heap_in_use();
        context::gl_context_destroy(c);
        (before as isize - heap_in_use() as isize, p, group)
    }
}

#[test]
fn a_released_group_leaves_no_binary_to_the_next() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        osal_set_ops(&OSAL);
        backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;

        /* two warm-ups: what a first link allocates for good is not counted */
        cycle(true);
        cycle(false);
        /* the binary is freed by the group's release, or it stays: the two
         * cycles differ in nothing else */
        let (deleted, ..) = cycle(true);
        let (released, p, group) = cycle(false);
        assert!(
            released > deleted,
            "the group's release did not free the program's binary ({released} bytes, {deleted} when it was deleted first)"
        );

        /* what no GL call shows of a leaked block: the next group on the
         * index sees an unlinked program, whatever the store holds */
        let c2 = context::gl_context_create(16, 16);
        assert!(!c2.is_null());
        assert_eq!((*c2).group, group, "the pool hands out the same group");
        let q = glCreateProgram();
        assert_eq!(q, p, "the same program name of the fresh group");
        while glGetError() != GL_NO_ERROR {}
        assert_eq!(length(q), 0, "an unlinked program has no binary");
        let (mut n, mut fmt) = (7, 0);
        let mut buf = [0u8; 4096];
        glGetProgramBinary(q, buf.len() as GLsizei, &mut n, &mut fmt, buf.as_mut_ptr().cast());
        assert_eq!((glGetError(), n), (GL_INVALID_OPERATION, 0));
        context::gl_context_destroy(c2);
    }
}
