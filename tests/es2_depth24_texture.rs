// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_DEPTH_COMPONENT24 textures on the ES 2.0 surface (item
//! es2-depth24-tex).
//!
//! A `report-es2` build lists GL_OES_depth24 (014f681df, for glmark2-es2
//! --off-screen's 24-bit depth renderbuffer) beside GL_OES_depth_texture and
//! GL_OES_required_internalformat. With the three listed,
//! OES_required_internalformat's table 3.4 takes DEPTH_COMPONENT24_OES as a
//! glTexImage2D internal format for (DEPTH_COMPONENT, UNSIGNED_INT), and
//! dEQP-GLES2 reads it so (glsFboCompletenessTests.cpp, the
//! "GL_OES_depth24 GL_OES_required_internalformat GL_OES_depth_texture"
//! entry: TEXTURE_VALID; the GL_OES_depth24 entry adds DEPTH_RENDERABLE and
//! REQUIRED_RENDERABLE). The GL refused it with GL_INVALID_VALUE, and the
//! Armadillo-X2 whole tree at 6b7e19ee
//! (tools/cts/log/2026-12-09-x2-gles2-6b7e19ee/, commit 488f8cbd5) failed
//! fbo.completeness.renderable.texture.{color0,depth,stencil}
//! .depth_component24 on it.
//!
//! This runs those three cases' GL calls (glsFboUtil.cpp glInitFlat and
//! RenderableTest::build: one 64x64 texture, glTexImage2D(GL_TEXTURE_2D, 0,
//! GL_DEPTH_COMPONENT24, 64, 64, 0, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT,
//! NULL), attached alone at the point) and asserts no error and a status
//! dEQP accepts: complete (or GL_FRAMEBUFFER_UNSUPPORTED, which ES2Checker
//! always allows) at the depth point, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT
//! (or UNSUPPORTED) at color0 and stencil, and the same answer as the
//! unsized GL_DEPTH_COMPONENT / GL_UNSIGNED_INT texture the GL stores it as.
//! It also holds that glTexImage2D still refuses what the extensions do not
//! name: DEPTH_COMPONENT24 with GL_UNSIGNED_SHORT, a cube face, a
//! DEPTH_STENCIL format, and the ES 3.0 float depth formats.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test es2_depth24_texture
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test es2_depth24_texture
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,report-es2 --test es2_depth24_texture
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,report-es2
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2
//! gate: test host-test,gpu-powervr,shaderc-online,report-es2
#![cfg(all(
    feature = "host-test",
    feature = "report-es2",
    any(feature = "gpu-vivante", feature = "gpu-v3d", feature = "gpu-powervr")
))]

use core::ffi::{c_char, c_void};
use std::ffi::CStr;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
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
    name: c"es2-depth24-texture".as_ptr() as *const c_char,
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
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        glBindTexture(GL_TEXTURE_2D, 0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn extensions() -> Vec<String> {
    // SAFETY: GL_EXTENSIONS is a static NUL-terminated string.
    let s = unsafe { CStr::from_ptr(glGetString(GL_EXTENSIONS) as *const c_char) };
    s.to_str().unwrap().split_whitespace().map(str::to_owned).collect()
}

/// A new bound GL_TEXTURE_2D (or cube map) and the error of its glTexImage2D.
fn tex(target: GLenum, internal: GLenum, format: GLenum, type_: GLenum) -> (GLuint, GLenum) {
    let mut t = 0;
    let bind = if target == GL_TEXTURE_2D { GL_TEXTURE_2D } else { GL_TEXTURE_CUBE_MAP };
    // SAFETY: one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(bind, t);
        glTexImage2D(target, 0, internal as GLint, 64, 64, 0, format, type_, core::ptr::null());
    }
    (t, err())
}

/// dEQP's RenderableTest: the texture alone at `point` of a new framebuffer;
/// the error of the attach and the status.
fn status_with(point: GLenum, t: GLuint) -> (GLenum, GLenum) {
    let mut fb = 0;
    // SAFETY: one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0);
        let e = err();
        let s = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        (e, s)
    }
}

const POINTS: [(&str, GLenum); 3] =
    [("color0", GL_COLOR_ATTACHMENT0), ("depth", GL_DEPTH_ATTACHMENT), ("stencil", GL_STENCIL_ATTACHMENT)];

/// The precondition: the build lists the three extensions dEQP reads together.
#[test]
fn the_list_names_the_three_extensions() {
    let _g = context();
    let ext = extensions();
    for name in ["GL_OES_depth24", "GL_OES_depth_texture", "GL_OES_required_internalformat"] {
        assert!(ext.iter().any(|e| e == name), "{name} listed");
    }
}

/// The three dEQP cases: no error, and a status dEQP accepts.
#[test]
fn renderable_texture_depth_component24() {
    let _g = context();
    for (n, point) in POINTS {
        let (t, e) = tex(GL_TEXTURE_2D, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT);
        assert_eq!(e, GL_NO_ERROR, "{n}: glTexImage2D(DEPTH_COMPONENT24, DEPTH_COMPONENT, UNSIGNED_INT)");
        let (e, s) = status_with(point, t);
        assert_eq!(e, GL_NO_ERROR, "{n}: glFramebufferTexture2D");
        let accepted: &[GLenum] = if point == GL_DEPTH_ATTACHMENT {
            &[GL_FRAMEBUFFER_COMPLETE, GL_FRAMEBUFFER_UNSUPPORTED]
        } else {
            &[GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, GL_FRAMEBUFFER_UNSUPPORTED]
        };
        assert!(accepted.contains(&s), "{n}: status 0x{s:x}, dEQP accepts {accepted:x?}");
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &t) };
    }
}

/// The sized texture is the unsized GL_DEPTH_COMPONENT / GL_UNSIGNED_INT one:
/// the same status at every point (complete at depth, not at the others).
#[test]
fn depth24_answers_as_the_unsized_depth_texture() {
    let _g = context();
    for (n, point) in POINTS {
        let (sized, e1) = tex(GL_TEXTURE_2D, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT);
        let (plain, e2) = tex(GL_TEXTURE_2D, GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT);
        assert_eq!((e1, e2), (GL_NO_ERROR, GL_NO_ERROR), "{n}");
        let a = status_with(point, sized);
        let b = status_with(point, plain);
        assert_eq!(a, b, "{n}: DEPTH_COMPONENT24 vs DEPTH_COMPONENT");
        let want =
            if point == GL_DEPTH_ATTACHMENT { GL_FRAMEBUFFER_COMPLETE } else { GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT };
        assert_eq!(a.1, want, "{n}");
        // SAFETY: two names.
        unsafe {
            glDeleteTextures(1, &sized);
            glDeleteTextures(1, &plain);
        }
    }
}

/// What the extensions do not name stays refused on the ES 2.0 surface.
#[test]
fn es2_teximage_still_refuses_the_rest() {
    let _g = context();
    for (n, target, internal, format, type_, want) in [
        /* table 3.4 pairs DEPTH_COMPONENT24 with UNSIGNED_INT only */
        (
            "DEPTH_COMPONENT24 / UNSIGNED_SHORT",
            GL_TEXTURE_2D,
            GL_DEPTH_COMPONENT24,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            GL_INVALID_OPERATION,
        ),
        /* OES_depth_texture: GL_TEXTURE_2D only */
        (
            "DEPTH_COMPONENT24 cube face",
            GL_TEXTURE_CUBE_MAP_POSITIVE_X,
            GL_DEPTH_COMPONENT24,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            GL_INVALID_OPERATION,
        ),
        /* the base is DEPTH_COMPONENT, not DEPTH_STENCIL */
        (
            "DEPTH_COMPONENT24 / DEPTH_STENCIL",
            GL_TEXTURE_2D,
            GL_DEPTH_COMPONENT24,
            GL_DEPTH_STENCIL_OES,
            GL_UNSIGNED_INT_24_8,
            GL_INVALID_OPERATION,
        ),
        /* ES 3.0's float depth formats: no ES 2.0 extension names them */
        (
            "DEPTH_COMPONENT32F",
            GL_TEXTURE_2D,
            GL_DEPTH_COMPONENT32F,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            GL_INVALID_VALUE,
        ),
        (
            "DEPTH32F_STENCIL8",
            GL_TEXTURE_2D,
            GL_DEPTH32F_STENCIL8,
            GL_DEPTH_STENCIL_OES,
            GL_UNSIGNED_INT_24_8,
            GL_INVALID_VALUE,
        ),
        /* the colour formats outside the extensions are unchanged */
        ("RGBA16F", GL_TEXTURE_2D, GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT_OES, GL_INVALID_VALUE),
        ("SRGB8_ALPHA8", GL_TEXTURE_2D, GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, GL_INVALID_VALUE),
        ("RGBA8UI", GL_TEXTURE_2D, GL_RGBA8UI, GL_RGBA, GL_UNSIGNED_BYTE, GL_INVALID_VALUE),
    ] {
        let (t, e) = tex(target, internal, format, type_);
        assert_eq!(e, want, "glTexImage2D({n})");
        // SAFETY: one name.
        unsafe { glDeleteTextures(1, &t) };
    }
}
