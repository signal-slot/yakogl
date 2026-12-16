// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 4's remaining GL-API Fails (plan #428, item fix-gl-api-rest), pinned
//! on the V3D build. HOST-ONLY: API verdicts, no pixels.
//!
//! The 15 rows and where each stands (host dEQP, `tools/cts/host-deqp-run.sh
//! --gpu=v3d`, at 2671952d9):
//!
//! * `lifetime.attach.deleted_output.buffer_transform_feedback` (LT): fixed
//!   since da0eede30 (a deleted buffer's name bound again is a new buffer);
//!   `lifetime` 3 of 3 Pass. Pinned by `a_deleted_buffers_name_is_a_new_buffer`.
//! * `negative_api.shader.uniformui_incompatible_type`, `.uniformuiv_...` and
//!   `negative_api.texture.texsubimage2d`/`texsubimage3d` (M1): not Fail on
//!   the host (`negative_api.shader` 62 of 62, `.texture` 103 of 103 Pass);
//!   the texsub rows are tests/es3_negapi_texsub.rs. The uniformui rows are
//!   pinned here by `uniformui_on_a_float_uniform_is_invalid_operation`.
//! * `negative_api.buffer.blit_framebuffer`: Pass on the host (35 of 37).
//! * `negative_api.buffer.blit_framebuffer_multisample` and
//!   `.read_pixels_fbo_format_mismatch`: RC8 (a 4-sample renderbuffer,
//!   plan #339; tests/es3_host_fails_v3d.rs).
//! * `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,
//!   depth_stencil,stencil}` (8): the same RC8 cause (the 4-sample
//!   renderbuffer is INCOMPLETE_ATTACHMENT); plan #339's.
//!
//! So 5 are fixed since earlier commits (lifetime 1, uniformui 2, texsubimage
//! 2), 1 is no Fail on the host, 2 + 8 are RC8, and nothing is left for the GL
//! core of this item.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_gl_api_rest_v3d
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-v3d", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::{glGetError, glGetIntegeri_v};
use yakogl::gl::types::*;
use yakogl::gl::vao::*;
use yakogl::gl::vertex::{glGetVertexAttribiv, glVertexAttribPointer};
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
    name: c"es3-gl-api-rest-v3d".as_ptr() as *const c_char,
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

static LIBRARY: Mutex<()> = Mutex::new(());
static CONTEXT: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let guard = LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    CONTEXT.call_once(|| {
        // SAFETY: both tables are statics, and the guard above is held.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &BACKEND;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    guard
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

/// dEQP lifetime.attach.deleted_output.buffer_transform_feedback without the
/// capture: buffer X is attached to a transform feedback object that is not
/// bound, deleted, and its name bound again without glGenBuffers. The name is
/// a new buffer; the object keeps pointing at the old one. The same for a
/// vertex array object (deleted_input.buffer_vertex_array).
#[test]
fn a_deleted_buffers_name_is_a_new_buffer() {
    let _g = context();
    clear_errors();
    // SAFETY: plain GL calls; one name each.
    unsafe {
        let (mut x, mut tf, mut vao) = (0, 0, 0);
        glGenBuffers(1, &mut x);
        glGenTransformFeedbacks(1, &mut tf);
        glGenVertexArrays(1, &mut vao);
        glBindBuffer(GL_ARRAY_BUFFER, x);
        glBufferData(GL_ARRAY_BUFFER, 64, core::ptr::null(), GL_DYNAMIC_DRAW);
        glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, tf);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, x);
        glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);
        glBindVertexArray(vao);
        glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE as GLboolean, 0, core::ptr::null());
        glBindVertexArray(0);
        assert_eq!(err(), GL_NO_ERROR);

        glDeleteBuffers(1, &x);
        assert_eq!(glIsBuffer(x), GL_FALSE as GLboolean);
        glBindBuffer(GL_ARRAY_BUFFER, x);
        glBufferData(GL_ARRAY_BUFFER, 32, core::ptr::null(), GL_DYNAMIC_DRAW);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glIsBuffer(x), GL_TRUE as GLboolean);

        glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, tf);
        let mut held = -1;
        glGetIntegeri_v(GL_TRANSFORM_FEEDBACK_BUFFER_BINDING, 0, &mut held);
        assert!(held != 0 && held as GLuint != x, "the object keeps the old buffer, not the new {x} ({held})");
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 0);
        glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, 0);

        glBindVertexArray(vao);
        let mut b = -1;
        glGetVertexAttribiv(0, GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, &mut b);
        glBindVertexArray(0);
        assert_ne!(b as GLuint, x, "the vertex array does not follow the name");
        glDeleteTransformFeedbacks(1, &tf);
        glDeleteVertexArrays(1, &vao);
        glDeleteBuffers(1, &x);
        assert_eq!(err(), GL_NO_ERROR);
    }
}

/// dEQP negative_api.shader.uniformui_incompatible_type / uniformuiv_...:
/// glUniform*ui on a float, int, bool or vec uniform of the wrong size is
/// GL_INVALID_OPERATION; on a uint it is accepted.
#[test]
fn uniformui_on_a_float_uniform_is_invalid_operation() {
    const VS: &str = "#version 300 es\nvoid main() { gl_Position = vec4(0.0); }\n";
    const FS: &str = "#version 300 es\nprecision mediump float;\nuniform float f;\nuniform uint u;\nuniform uvec2 u2;\nout vec4 o;\nvoid main() { o = vec4(f + float(u + u2.x)); }\n";
    let _g = context();
    clear_errors();
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        let p = glCreateProgram();
        for (ty, text) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
            let text = CString::new(text).unwrap();
            let s = glCreateShader(ty);
            let src: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, src.as_ptr(), core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        glUseProgram(p);
        let loc = |n: &str| glGetUniformLocation(p, CString::new(n).unwrap().as_ptr());
        let (f, u, u2) = (loc("f"), loc("u"), loc("u2"));
        let v = [1u32, 2];
        assert_eq!(err(), GL_NO_ERROR);
        glUniform1ui(f, 1);
        assert_eq!(err(), GL_INVALID_OPERATION, "uint into a float");
        glUniform1uiv(f, 1, v.as_ptr());
        assert_eq!(err(), GL_INVALID_OPERATION, "uint[] into a float");
        glUniform2ui(u, 1, 2);
        assert_eq!(err(), GL_INVALID_OPERATION, "uvec2 into a uint");
        glUniform1uiv(u2, 1, v.as_ptr());
        assert_eq!(err(), GL_INVALID_OPERATION, "uint[] into a uvec2");
        glUniform1ui(u, 1);
        glUniform2uiv(u2, 1, v.as_ptr());
        assert_eq!(err(), GL_NO_ERROR, "the matching calls");
        glUseProgram(0);
        glDeleteProgram(p);
    }
}
