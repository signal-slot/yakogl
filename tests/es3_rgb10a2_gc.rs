// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): GL_RGB10_A2 is the 10/10/10/2 surface,
//! not RGBA8 (rule file tools/cts/x2-gles3-families/gc-rgb10a2-held-rgba8.txt,
//! dEQP-GLES3 state_query.rbo, es3fRboStateQueryTests.cpp:223).
//!
//! `GC_SAMPLED_TEXFMTS` holds `GLES_TEXFMT_RGB10A2` (the descriptor decodes
//! it as A2B10G10R10, docs/es3/gc-formats.md section 2; the pixel engine
//! renders it as `PE_FORMAT_A2B10G10R10`, state_3d.xml.h:103), so
//! `rt_format_drawable(GLES_SURF_RGB10_A2)` is true and the GL core keeps the
//! format in its own surface instead of RGBA8 (sizes 8/8/8/8). Held here:
//!
//! - the mask bit and `rt_format_drawable`;
//! - a GL_RGB10_A2 renderbuffer and texture attachment answer RED/GREEN/BLUE/
//!   ALPHA_SIZE 10/10/10/2 (RGBA8 stays 8/8/8/8), UNSIGNED_NORMALIZED;
//! - the format words: the render target takes `PE_FORMAT_A2B10G10R10` in the
//!   extended set (value read from the rnndb header by name), the texture
//!   descriptor `TEXTURE_FORMAT_EXT_A2B10G10R10`.
//!
//! HOST-ONLY: nothing was drawn on the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_rgb10a2_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code, unused_imports)]

const STATE_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/state_3d.xml.h"));
const COMMON_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/common_3d.xml.h"));

fn rnndb(text: &str, name: &str) -> u32 {
    let line = text
        .lines()
        .find(|l| l.starts_with("#define") && l.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("{name} is in the header"));
    u32::from_str_radix(line.split_whitespace().nth(2).unwrap().trim_start_matches("0x"), 16).unwrap()
}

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

const NULL: *const c_void = core::ptr::null();
const N: GLsizei = 4;

const ATT_SIZES: [GLenum; 4] = [
    GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
    GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
];
const RB_SIZES: [GLenum; 4] =
    [GL_RENDERBUFFER_RED_SIZE, GL_RENDERBUFFER_GREEN_SIZE, GL_RENDERBUFFER_BLUE_SIZE, GL_RENDERBUFFER_ALPHA_SIZE];
const BITS: [GLenum; 4] = [GL_RED_BITS, GL_GREEN_BITS, GL_BLUE_BITS, GL_ALPHA_BITS];

#[derive(Clone, Copy)]
enum Kind {
    Texture,
    Renderbuffer,
}

const KINDS: [(Kind, &str); 2] = [(Kind::Texture, "texture"), (Kind::Renderbuffer, "renderbuffer")];

/// A colour attachment name: its internal format, what the fallback build
/// answers for its channel sizes, and its name.
struct Target {
    internalformat: GLenum,
    sizes: [GLint; 4],
    name: &'static str,
}

/// The one pair ES 3.0 table 3.2 gives each internal format.
fn upload_pair(internalformat: GLenum) -> (GLenum, GLenum) {
    if internalformat == GL_RGB10_A2 {
        (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV)
    } else {
        (GL_RGBA, GL_UNSIGNED_BYTE)
    }
}

fn attachment(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one integer.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "attachment pname {pname:#x}");
    v
}

fn rb_param(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one integer.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "renderbuffer pname {pname:#x}");
    v
}

fn integer(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one integer.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetIntegerv {pname:#x}");
    v
}

/// (internal format, RED/GREEN/BLUE/ALPHA sizes, name)
const TARGETS: [(GLenum, [GLint; 4], &str); 2] =
    [(GL_RGB10_A2, [10, 10, 10, 2], "RGB10_A2"), (GL_RGBA8, [8, 8, 8, 8], "RGBA8")];

#[test]
fn the_class_is_sampled_and_drawable() {
    let _g = context();
    assert_ne!(backend::GC_SAMPLED_TEXFMTS & backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGB10A2), 0);
    assert!(backend::rt_format_drawable(backend::GLES_SURF_RGB10_A2));
}

#[test]
fn renderbuffer_sizes_are_10_10_10_2() {
    let _g = context();
    for (fmt, want, name) in TARGETS {
        let (mut rb, mut sizes) = (0, [-1; 4]);
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, fmt, N, N);
            assert_eq!(err(), GL_NO_ERROR, "{name} storage");
        }
        for (s, p) in sizes.iter_mut().zip(RB_SIZES) {
            *s = rb_param(p);
        }
        let format = rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT);
        // SAFETY: plain GL calls.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            glDeleteRenderbuffers(1, &rb);
        }
        assert_eq!(sizes, want, "{name} RENDERBUFFER_RED/GREEN/BLUE/ALPHA_SIZE");
        assert_eq!(format as GLenum, fmt, "{name} RENDERBUFFER_INTERNAL_FORMAT");
    }
}

#[test]
fn attachment_sizes_are_10_10_10_2() {
    let _g = context();
    for (fmt, want, name) in TARGETS {
        for (kind, k) in KINDS {
            let (mut fb, mut obj) = (0, 0);
            let (format, type_) = upload_pair(fmt);
            // SAFETY: room for one name each; no pixels; plain GL calls.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                match kind {
                    Kind::Texture => {
                        glGenTextures(1, &mut obj);
                        glBindTexture(GL_TEXTURE_2D, obj);
                        glTexImage2D(GL_TEXTURE_2D, 0, fmt as GLint, N, N, 0, format, type_, NULL);
                        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, obj, 0);
                    }
                    Kind::Renderbuffer => {
                        glGenRenderbuffers(1, &mut obj);
                        glBindRenderbuffer(GL_RENDERBUFFER, obj);
                        glRenderbufferStorage(GL_RENDERBUFFER, fmt, N, N);
                        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, obj);
                    }
                }
                assert_eq!(err(), GL_NO_ERROR, "{name} {k} setup");
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{name} {k}");
            }
            let sizes = ATT_SIZES.map(attachment);
            let ct = attachment(GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE);
            // SAFETY: the names are the ones made above.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
                match kind {
                    Kind::Texture => glDeleteTextures(1, &obj),
                    Kind::Renderbuffer => glDeleteRenderbuffers(1, &obj),
                }
            }
            assert_eq!(sizes, want, "{name} {k} attachment RED/GREEN/BLUE/ALPHA_SIZE");
            assert_eq!(ct, GL_UNSIGNED_NORMALIZED as GLint, "{name} {k} COMPONENT_TYPE");
        }
    }
}

#[test]
fn the_format_words_are_a2b10g10r10() {
    use yakogl::vivante::backend::pe_color_format;
    use yakogl::vivante::regs::*;
    use yakogl::vivante::texture::gc_texfmt;
    assert_eq!(GC_PE_FORMAT_A2B10G10R10, rnndb(STATE_3D, "PE_FORMAT_A2B10G10R10"));
    assert_eq!(pe_color_format(backend::GLES_SURF_RGB10_A2), (GC_PE_FORMAT_A2B10G10R10, true));
    /* the unsigned-integer twin keeps its own format */
    assert_eq!(pe_color_format(backend::GLES_SURF_RGB10_A2UI), (GC_PE_FORMAT_A2B10G10R10UI, true));
    let t = gc_texfmt(backend::GLES_TEXFMT_RGB10A2);
    assert_eq!((t.format, t.format_ext), (0, rnndb(COMMON_3D, "TEXTURE_FORMAT_EXT_A2B10G10R10")));
    assert_eq!(t.format_ext, GC_TEX_FORMAT_EXT_A2B10G10R10);
}
