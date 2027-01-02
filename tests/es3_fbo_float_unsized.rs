// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An unsized GL_RED or GL_RG texture of type GL_FLOAT is refused, so that no
//! framebuffer is complete with one.
//!
//! HOST-ONLY: API verdicts of the GL core on the host stand-in back end,
//! never pictures.
//!
//! ES 3.0.6 tables 3.2 and 3.3 pair GL_FLOAT with the sized names R32F and
//! RG32F only; the unsized pairs are GL_OES_texture_float's, which no build
//! lists (issue #24). Until plan #454 the GL core took the texture and the
//! framebuffer was complete, and dEQP-GLES3.functional.fbo.completeness.
//! renderable.texture.color0.red_float and .rg_float failed with "Framebuffer
//! checked as complete, expected incomplete" on all three GPUs
//! (tools/cts/log/2026-12-05-am62p-gles3-637c0dd5-rows01-10,
//! 2026-12-11-x2-gles3-5b091df8-rows01-13 (measured on the Armadillo-X2),
//! 2026-12-11-reterminal-gles3-84bc7a3e-rows00-15). That plan made the
//! attachment incomplete; now glTexImage2D refuses the pair. dEQP takes either:
//! of a format no listed extension adds it accepts a GL error
//! (glsFboUtil.cpp, FboVerifier::validStatusCodes).
//!
//! Host dEQP, HOST-ONLY, before -> after plan #454's fix. The two gles3 cases are in
//! VK-GL-CTS's aosp_mustpass gles3-main.txt (the boards' list) but in neither
//! list tools/cts/host-deqp-run.sh reads, so they were run by name with the
//! deqp-gles3 and library that script builds (its run_chunk flags, 256x256
//! pbuffer); gles2 is the script's own `MODULE=gles2 ... fbo.completeness`.
//!
//! ```text
//! gles3 texture.color0.red_float  v3d Fail -> Pass  powervr Fail -> Pass  vivante Fail -> Pass
//! gles3 texture.color0.rg_float   v3d Fail -> Pass  powervr Fail -> Pass  vivante Fail -> Pass
//! gles2 fbo.completeness.renderable.{texture,renderbuffer}.{color0,depth,stencil}.red_float
//!                                 v3d Pass -> Pass  powervr Pass -> Pass  vivante Pass -> Pass
//! ```
//!
//! "Fail" was "Framebuffer checked as complete, expected incomplete". The
//! ES 2.0 report keeps its answer: it lists no GL_OES_texture_float and
//! refuses the texture at glTexImage2D (`report-es2` row below).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fbo_float_unsized
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_fbo_float_unsized
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_fbo_float_unsized
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,color-buffer-float --test es3_fbo_float_unsized
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test es3_fbo_float_unsized
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,color-buffer-float
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2

#![cfg(feature = "host-test")]

use core::ffi::{c_char, c_void, CStr};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::{glGetError, glGetString, glPixelStorei};
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host ---------------------------------------------- */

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
    name: c"es3-fbo-float-unsized".as_ptr() as *const c_char,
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
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            #[cfg(feature = "shaderc-online")]
            {
                yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            }
            assert!(!context::gl_context_create(16, 16).is_null());
        });
        /* the host knob is off unless a test's `Claimed` guard is alive */
        HOST_R32F_RT.store(false, core::sync::atomic::Ordering::Relaxed);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// The GPU this build is for, as the messages name it.
const GPU: &str = if cfg!(feature = "gpu-powervr") {
    "powervr"
} else if cfg!(feature = "gpu-vivante") {
    "vivante"
} else if cfg!(feature = "gpu-v3d") {
    "v3d"
} else {
    "other"
};

/// Is `name` in `glGetString(GL_EXTENSIONS)`?
fn in_extension_string(name: &str) -> bool {
    // SAFETY: plain GL call; the string is the build's static, NUL-terminated.
    let s = unsafe { glGetString(GL_EXTENSIONS) };
    assert!(!s.is_null(), "{GPU}: glGetString(GL_EXTENSIONS)");
    // SAFETY: non-null and NUL-terminated (above).
    let s = unsafe { CStr::from_ptr(s as *const c_char) }.to_str().unwrap();
    s.split(' ').any(|e| e == name)
}

/// The status of a new framebuffer whose colour attachment 0 is a new 16 x 16
/// texture made by glTexImage2D(`internalformat`, `format`, `type_`) with no
/// error.
fn texture_target_status(internalformat: GLenum, format: GLenum, type_: GLenum) -> GLenum {
    let (mut fb, mut t) = (0, 0);
    // SAFETY: room for one name each; no pixels; plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internalformat as GLint, 16, 16, 0, format, type_, core::ptr::null());
        assert_eq!(err(), GL_NO_ERROR, "{GPU}: texture {internalformat:#x}/{type_:#x}");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(err(), GL_NO_ERROR, "{GPU}: attached {internalformat:#x}/{type_:#x}");
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(err(), GL_NO_ERROR, "{GPU}: status {internalformat:#x}/{type_:#x}");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(1, &t);
        status
    }
}

/// The two unsized float textures dEQP's red_float and rg_float make.
const UNSIZED_FLOAT: [(GLenum, &str); 2] = [(GL_RED, "RED/FLOAT"), (GL_RG, "RG/FLOAT")];

/* ---- ES 3.0 --------------------------------------------------------------- */

/// glTexImage2D's error for a 16 x 16 unsized `f` texture of type FLOAT.
fn float_texture_error(f: GLenum) -> GLenum {
    let mut t = 0;
    // SAFETY: room for one name; no pixels; plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, f as GLint, 16, 16, 0, f, GL_FLOAT, core::ptr::null());
        let e = err();
        glDeleteTextures(1, &t);
        e
    }
}

/// An unsized RED or RG texture of type FLOAT is in neither table 3.2 nor 3.3
/// and needs GL_OES_texture_float, which no build lists: GL_INVALID_OPERATION,
/// whether or not the build lists GL_EXT_color_buffer_float.
#[test]
fn unsized_red_rg_float_is_refused() {
    let _g = context();
    if yakogl::REPORT_ES2 {
        return;
    }
    assert!(!in_extension_string("GL_OES_texture_float"), "{GPU}: GL_OES_texture_float listed");
    for (f, label) in UNSIZED_FLOAT {
        assert_eq!(float_texture_error(f), GL_INVALID_OPERATION, "{GPU}: {label}");
    }
}

/// The type is what is refused: the same unsized formats of type
/// UNSIGNED_BYTE stay colour-renderable (GL_EXT_texture_rg's R8 / RG8).
#[test]
fn unsized_red_rg_unsigned_byte_stay_complete() {
    let _g = context();
    for (f, label) in [(GL_RED, "RED/UNSIGNED_BYTE"), (GL_RG, "RG/UNSIGNED_BYTE")] {
        assert_eq!(texture_target_status(f, f, GL_UNSIGNED_BYTE), GL_FRAMEBUFFER_COMPLETE, "{GPU}: {label}");
    }
}

/* ---- ES 2.0 --------------------------------------------------------------- */

/// The ES 2.0 report keeps its answer: it lists no GL_OES_texture_float, so
/// glTexImage2D refuses an unsized RED or RG FLOAT texture with
/// GL_INVALID_ENUM before any framebuffer sees it, and an unsized
/// RED / UNSIGNED_BYTE texture (GL_EXT_texture_rg) stays complete. dEQP-GLES2
/// fbo.completeness's red_float passes on every board on that refusal.
#[test]
fn es2_report_unsized_float_unchanged() {
    let _g = context();
    if !yakogl::REPORT_ES2 {
        return;
    }
    assert!(!in_extension_string("GL_OES_texture_float"), "{GPU}: ES 2.0 lists GL_OES_texture_float");
    for (f, label) in UNSIZED_FLOAT {
        let e = float_texture_error(f);
        assert_eq!(e, GL_INVALID_ENUM, "{GPU}: ES 2.0 glTexImage2D {label}");
    }
}
