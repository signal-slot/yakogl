// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): GL_RGB10_A2 is held as 10/10/10/2, not as RGBA8
//! (item fix-gc-rgb10a2; dEQP-GLES3 state_query.rbo.* read 8/8/8/8,
//! es3fRboStateQueryTests.cpp:223).
//!
//! `GLES_TEXFMT_RGB10A2` was missing from `GC_SAMPLED_TEXFMTS`, so
//! `rt_format_drawable(GLES_SURF_RGB10_A2)` was false and the core held the
//! renderbuffer as RGBA8. Now the class is in the mask and:
//!
//! - a GL_RGB10_A2 renderbuffer and texture attachment answer
//!   10/10/10/2 (RGBA8 answers 8/8/8/8 for contrast), and the framebuffer
//!   is complete;
//! - the surface maps to PE_FORMAT_A2B10G10R10 (0x16, rnndb name) and the
//!   texture class to TEXTURE_FORMAT_EXT_A2B10G10R10, both read from the
//!   rnndb headers by name.
//!
//! HOST-ONLY: no pixel is drawn; whether the PE stores the word is the
//! board's (the X2).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_rgb10a2_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-vivante", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, GLES_SURF_RGB10_A2, GLES_TEXFMT_RGB10A2};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::pe_color_format;
use yakogl::vivante::regs::*;
use yakogl::vivante::texture::{format_words, gc_texfmt};

fn rnndb(file: &str, name: &str) -> u32 {
    let path = format!("{}/driver/src/vivante/hw/{file}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).expect("the vendored rnndb header");
    let line = text
        .lines()
        .find(|l| l.starts_with("#define") && l.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("{name} is in {file}"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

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
    name: c"es3-rgb10a2-gc".as_ptr() as *const c_char,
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
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    while err() != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const NULL: *const c_void = core::ptr::null();
const N: GLsizei = 4;

fn sizes_of(internalformat: GLenum, texture: bool) -> [GLint; 4] {
    let (mut fb, mut obj) = (0, 0);
    let mut out = [0; 4];
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        if texture {
            glGenTextures(1, &mut obj);
            glBindTexture(GL_TEXTURE_2D, obj);
            let ty = if internalformat == GL_RGB10_A2 { GL_UNSIGNED_INT_2_10_10_10_REV } else { GL_UNSIGNED_BYTE };
            glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, N, N, 0, GL_RGBA, ty, NULL);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, obj, 0);
        } else {
            glGenRenderbuffers(1, &mut obj);
            glBindRenderbuffer(GL_RENDERBUFFER, obj);
            glRenderbufferStorage(GL_RENDERBUFFER, internalformat, N, N);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, obj);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let att = [
            GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
        ];
        for (o, p) in out.iter_mut().zip(att) {
            glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, p, o);
        }
        if !texture {
            let rb = [
                GL_RENDERBUFFER_RED_SIZE,
                GL_RENDERBUFFER_GREEN_SIZE,
                GL_RENDERBUFFER_BLUE_SIZE,
                GL_RENDERBUFFER_ALPHA_SIZE,
            ];
            let mut q = [0; 4];
            for (o, p) in q.iter_mut().zip(rb) {
                glGetRenderbufferParameteriv(GL_RENDERBUFFER, p, o);
            }
            assert_eq!(q, out, "renderbuffer query equals the attachment query");
        }
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        if texture {
            glDeleteTextures(1, &obj);
        } else {
            glDeleteRenderbuffers(1, &obj);
        }
    }
    assert_eq!(err(), GL_NO_ERROR);
    out
}

#[test]
fn rgb10a2_renderbuffer_and_texture_answer_10_10_10_2() {
    let _g = context();
    assert!(backend::rt_format_drawable(GLES_SURF_RGB10_A2), "the class is in GC_SAMPLED_TEXFMTS");
    assert_eq!(sizes_of(GL_RGB10_A2, false), [10, 10, 10, 2], "renderbuffer");
    assert_eq!(sizes_of(GL_RGB10_A2, true), [10, 10, 10, 2], "texture attachment");
    assert_eq!(sizes_of(GL_RGBA8, false), [8, 8, 8, 8], "RGBA8 for contrast");
}

#[test]
fn rgb10a2_format_words_are_the_rnndb_ones() {
    assert_ne!(backend::GC_SAMPLED_TEXFMTS & backend::gles_texfmt_bit(GLES_TEXFMT_RGB10A2), 0);
    assert_eq!(GC_PE_FORMAT_A2B10G10R10, rnndb("state_3d.xml.h", "PE_FORMAT_A2B10G10R10"));
    assert_eq!(pe_color_format(GLES_SURF_RGB10_A2), (GC_PE_FORMAT_A2B10G10R10, true));
    assert_eq!(GC_TEX_FORMAT_EXT_A2B10G10R10, rnndb("common_3d.xml.h", "TEXTURE_FORMAT_EXT_A2B10G10R10"));
    let f = gc_texfmt(GLES_TEXFMT_RGB10A2);
    assert!(f.decoded);
    assert_eq!(f.format_ext, GC_TEX_FORMAT_EXT_A2B10G10R10);
    let _ = format_words;
}
