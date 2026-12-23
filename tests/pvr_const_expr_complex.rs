// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (TI AM62P, BXS-4-64): dEQP-GLES3
//! `shaders.constant_expressions.other.complex_vertex` and `complex_fragment`
//! compile and link on the online compiler (family
//! tools/cts/am62p-gles3-families/pvr-const-expr-complex.txt, issue #313).
//!
//! At 637c0dd5 both cases failed with "expected shaders to compile and link
//! properly": the shader folds `min(gl_MaxDrawBuffers, 4)` into a switch
//! label, and the back end then answered DRAW_TARGETS 3. c72c90f8f ("pvr:
//! DRAW_TARGETS is 4 in the ES 3.0 report") made `gl_MaxDrawBuffers` 4; the
//! only host cover before was tests/es3_draw_targets_default.rs, an
//! array-size equality. Pinned here is dEQP's own source (the `complex` case
//! of constant_expressions.test, copied below) in both stages, wrapped as
//! the sglr harness wraps it: both compile and link. The folded value is not
//! read back: no draw of the case runs on the host model.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_const_expr_complex
//! ```
//! Under `report-es2`, or without `shaderc-online`, the file is empty.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and a recording back end ---- */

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

/// A recording stand-in. The storage class the GL core picks does not depend
/// on the layout answers; the sampled classes are the PowerVR's (`gpu-powervr`).
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"pvr-const-expr-complex".as_ptr() as *const c_char,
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

const W: u32 = 167;
const H: u32 = 103;

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(W, H).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glActiveTexture(GL_TEXTURE0);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile: {text}");
        s
    }
}

/// The body of the `complex` case (constant_expressions.test), verbatim.
const BODY: &str = r#"
    struct T
    {
        vec4 v;
    };

    struct S
    {
        T t;
        int i;
        bool b;
    };

    void main()
    {
        const T   t  = T(vec4(1.0));
        const S   s  = S(t, 42, true);
        const int _0 = int(sin(0.0));
        const int _1 = int(1.0);
        const int _2 = 2 + int(float(_0>_1));
        const int _3 = min(gl_MaxVertexAttribs, 16)/4 - 1;
        const int _4 = min(gl_MaxDrawBuffers, 4);
        const ivec4 nums = ivec4(0, 1, 2, 3);

        switch(int(in0))
        {
            case int(float(_0)):
                out0 = ((true!=false) && (!false)) ? 0 : 25;
                break;
            case ivec3(_1).x:
                out0 = 3*18/9-5;
                break;
            case nums[_2]:
                out0 = int(length(vec4(1.0))+0.001);
                break;
            case _3:
                out0 = 3;
                break;
            case clamp(_4, 1, 6):
                out0 = (s.i-2)/10;
                break;
            case max(3, 5):
                out0 = 10;
                break;
            default:
                out0 = 100;

        }
        OUTPUT
    }
"#;

/// dEQP's sglr wrapping of the case as a vertex shader.
fn case_vertex() -> String {
    let body = BODY.replace("OUTPUT", "v_out = out0; gl_Position = dEQP_Position;");
    format!(
        "#version 300 es\nprecision highp float;\nin highp vec4 dEQP_Position;\nin highp float in0;\n\
         flat out highp int v_out;\nhighp int out0;\n{body}"
    )
}

fn plain_fragment() -> String {
    "#version 300 es\nprecision highp float;\nflat in highp int v_out;\n\
     layout(location = 0) out mediump vec4 dEQP_FragColor;\n\
     void main() { dEQP_FragColor = vec4(float(v_out) / 255.0); }\n"
        .to_string()
}

/// dEQP's sglr wrapping of the case as a fragment shader.
fn case_fragment() -> String {
    let body = BODY.replace("OUTPUT", "dEQP_FragColor = vec4(float(out0) / 255.0, 0.0, 0.0, 1.0);");
    format!(
        "#version 300 es\nprecision highp float;\nflat in highp float in0;\n\
         layout(location = 0) out mediump vec4 dEQP_FragColor;\nhighp int out0;\n{body}"
    )
}

fn plain_vertex() -> String {
    "#version 300 es\nin highp vec4 dEQP_Position;\nin highp float a_in0;\nflat out highp float in0;\n\
     void main() { in0 = a_in0; gl_Position = dEQP_Position; }\n"
        .to_string()
}

fn link(vs: &str, fs: &str) {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls on the one context.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {vs}\n{fs}");
        glDeleteProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
    }
}

#[test]
fn complex_vertex_compiles_and_links() {
    let _g = context();
    link(&case_vertex(), &plain_fragment());
}

#[test]
fn complex_fragment_compiles_and_links() {
    let _g = context();
    link(&plain_vertex(), &case_fragment());
}
