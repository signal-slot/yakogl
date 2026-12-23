// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL-core paths that read or write a texture's storage on the CPU wait
//! for a mip chain the back end made in its own image
//! (`texture::chain_back`, `backend::return_mipmap_chain`), plan #583 / issue
//! #24, docs/notes/gc-tiled-storage.md section 2:
//!
//! * a transform-feedback capture whose vertex shader samples the texture
//!   (`tf_capture::settle_for_read`);
//! * `glFramebufferTextureLayer` attaching a level above 0 (as
//!   `glFramebufferTexture2D` does);
//! * the destination texture of a colour `glBlitFramebuffer`.
//!
//! The back end is a stand-in that answers `generate_mipmap` with the whole
//! chain, and counts the `return_mipmap_chain` calls. A 3D or 2D array
//! texture never gets a GPU chain from the GL core today, so the layer test
//! raises `chain_in_backend` itself, as a back end that owns the layout of
//! such a texture will.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_chain_back_readers
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::GlesTextureBind;
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one --- */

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

/// The calls of `return_mipmap_chain` so far.
static RETURNED: AtomicU32 = AtomicU32::new(0);

/// The whole chain, made in the back end's own image (the answer 1).
unsafe extern "C" fn b_generate_mipmap(_b: *const GlesTextureBind, _levels: u32) -> i32 {
    1
}
unsafe extern "C" fn b_return_chain(_b: *const GlesTextureBind, _levels: u32) {
    RETURNED.fetch_add(1, Ordering::SeqCst);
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
    name: c"gl-chain-back-readers".as_ptr() as *const c_char,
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
    generate_mipmap: Some(b_generate_mipmap),
    return_mipmap_chain: Some(b_return_chain),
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
            yakogl::backend::g_backend = &BACKEND;
            #[cfg(feature = "shaderc-online")]
            {
                yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            }
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        for unit in 0..4 {
            glBindSampler(unit, 0);
        }
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn returned() -> u32 {
    RETURNED.load(Ordering::SeqCst)
}

/// A `w` x `h` RGBA8 2D texture bound on unit 0, level 0 uploaded, whose
/// chain the back end made (`glGenerateMipmap`): the texture is waiting for
/// its chain to come back. Returns its name.
fn chained_texture(w: GLsizei, h: GLsizei) -> GLuint {
    let texels = vec![0x40u8; (w * h * 4) as usize];
    let mut t = 0;
    // SAFETY: plain GL calls; the texels outlive the upload.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(err(), GL_NO_ERROR);
    t
}

/// The slot of the used texture object of `target` whose level 0 is
/// `w` x `h` (each test uses sizes of its own).
fn slot_of_sized(target: GLenum, w: GLsizei, h: GLsizei) -> usize {
    let c = yakogl::gl::context::current().expect("a current context");
    c.objs_ref()
        .textures
        .iter()
        .position(|t| t.used && t.target == target && t.width == w as _ && t.height == h as _)
        .expect("the texture object")
}

fn chain_in_backend(slot: usize) -> bool {
    yakogl::gl::context::current().expect("a current context").objs_ref().textures[slot].chain_in_backend
}

/// A framebuffer with `tex` level 0 at its colour attachment 0.
fn fbo_of(tex: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    f
}

/// The sanity of the rig: the chain is the back end's after glGenerateMipmap
/// and nothing has come back yet.
#[test]
fn the_chain_is_the_back_ends_after_generate_mipmap() {
    let _g = context();
    let before = returned();
    let t = chained_texture(8, 8);
    assert!(chain_in_backend(slot_of_sized(GL_TEXTURE_2D, 8, 8)));
    assert_eq!(returned(), before);
    // SAFETY: plain GL call.
    unsafe { glDeleteTextures(1, &t) };
}

/// A capture whose vertex shader samples the texture waits for its chain.
#[test]
fn a_capture_that_samples_the_texture_returns_the_chain() {
    let _g = context();
    let t = chained_texture(4, 4);
    let slot = slot_of_sized(GL_TEXTURE_2D, 4, 4);
    let vs = "#version 300 es\nprecision highp float;\nuniform sampler2D s;\nlayout(location = 0) in vec4 a;\n\
              out vec4 v;\nvoid main() { v = texture(s, a.xy);\n gl_Position = vec4(0.0); }\n";
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let inputs = [[0.5f32, 0.5, 0.0, 1.0]];
    let before = returned();
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        let mk = |ty, text: &str| {
            let text = CString::new(text).unwrap();
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        };
        let p = glCreateProgram();
        glAttachShader(p, mk(GL_VERTEX_SHADER, vs));
        glAttachShader(p, mk(GL_FRAGMENT_SHADER, fs));
        let name = CString::new("v").unwrap();
        let names = [name.as_ptr()];
        glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, core::ptr::null(), GL_DYNAMIC_READ);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE as GLboolean, 0, inputs.as_ptr().cast());
        glBeginTransformFeedback(GL_POINTS);
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(err(), GL_NO_ERROR, "the capture is not refused");
        glEndTransformFeedback();
        glDisableVertexAttribArray(0);
        glUseProgram(0);
        glDeleteBuffers(1, &b);
        glDeleteTextures(1, &t);
    }
    assert_eq!(returned(), before + 1, "the capture reads the texels: the chain came back first");
    assert!(!chain_in_backend(slot), "and the texture is GL's again");
}

/// glFramebufferTextureLayer at a level above 0 returns a pending chain, at
/// level 0 it does not (as glFramebufferTexture2D).
#[test]
fn attaching_a_layer_of_a_level_above_zero_returns_the_chain() {
    let _g = context();
    let mut t = 0;
    let mut f = 0;
    // SAFETY: plain GL calls; the texels outlive the upload.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D_ARRAY, t);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        for l in 0..2 {
            let (w, h) = (6 >> l, 6 >> l);
            let texels = vec![0u8; (w * h * 2 * 4) as usize];
            glTexImage3D(
                GL_TEXTURE_2D_ARRAY,
                l,
                GL_RGBA8 as GLint,
                w,
                h,
                2,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                texels.as_ptr().cast(),
            );
        }
        assert_eq!(err(), GL_NO_ERROR);
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
    }
    let slot = slot_of_sized(GL_TEXTURE_2D_ARRAY, 6, 6);
    let raise = || {
        yakogl::gl::context::current().unwrap().objs().textures[slot].chain_in_backend = true;
    };
    // SAFETY: plain GL calls.
    unsafe {
        let before = returned();
        raise();
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 1);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(returned(), before, "level 0: the chain stays the back end's");
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 1, 1);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(returned(), before + 1, "level 1: the chain came back");
        assert!(!chain_in_backend(slot));
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, 0, 0, 0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &f);
        glDeleteTextures(1, &t);
    }
}

/// A colour blit into a texture waits for the chain of the destination.
#[test]
fn a_colour_blit_into_a_texture_returns_its_chain() {
    let _g = context();
    let src = chained_texture(5, 5);
    // the source needs no chain of its own: it is the destination that is chained
    let dst = chained_texture(7, 7);
    let slot = slot_of_sized(GL_TEXTURE_2D, 7, 7);
    assert!(chain_in_backend(slot));
    let (fs, fd) = (fbo_of(src), fbo_of(dst));
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fs);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fd);
        let before = returned();
        glBlitFramebuffer(0, 0, 5, 5, 0, 0, 5, 5, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(err(), GL_NO_ERROR);
        assert!(returned() > before, "the destination's chain came back before the CPU wrote it");
        assert!(!chain_in_backend(slot));
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(2, [fs, fd].as_ptr());
        glDeleteTextures(1, &src);
        glDeleteTextures(1, &dst);
    }
}
