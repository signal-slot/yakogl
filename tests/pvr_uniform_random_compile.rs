// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The footprint behind dEQP-GLES3 `functional.uniform_api.random.23` and
//! `.83` on the PowerVR online back end, through the GL API on the host.
//!
//! Both cases hand glCompileShader a vertex shader that declares dozens of
//! uniforms (struct arrays of matrices), each compared in line with a
//! constant and folded into one varying. No single construct is refused; the
//! program is long. `random.83`'s vertex stage builds to about 75 KB of USC
//! code, and the chain's image buffer (`chain::MAX_IMAGE_BYTES`) was 64 KiB
//! until a0ee07e3 raised it, so glCompileShader failed with
//! `Usc(Build(Unsupported("the shader does not fit the buffer")))`.
//!
//! This test writes its own GLSL ES 3.00 pair of that footprint (a generated
//! text, not the dEQP source): `UNIFORMS` struct-array uniforms whose
//! elements are all compared inline. It asserts that compile and link
//! succeed. At a0ee07e3^ (64 KiB buffer) this text is refused with the
//! message above; the sizes are chosen to stay between that buffer and the
//! compiler's scratch arena and the 384-vector uniform limit.
//!
//! HOST-ONLY: the verdicts are the compile, the link and the reflection;
//! nothing is drawn.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_uniform_random_compile
//! ```
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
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
    name: c"pvr-uniform-random-compile".as_ptr() as *const c_char,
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
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

/// glCompileShader: the shader, or its info log.
fn shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source and a log buffer.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            return Ok(s);
        }
        let mut log = [0 as c_char; 1024];
        glGetShaderInfoLog(s, 1024, core::ptr::null_mut(), log.as_mut_ptr());
        glDeleteShader(s);
        Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned())
    }
}

/// Both stages compiled and linked: the program, or the failing step's log.
fn program(vs_src: &str, fs_src: &str) -> Result<GLuint, String> {
    let vs = shader(GL_VERTEX_SHADER, vs_src).map_err(|e| format!("vertex compile: {e}"))?;
    let fs = shader(GL_FRAGMENT_SHADER, fs_src).map_err(|e| format!("fragment compile: {e}"))?;
    // SAFETY: plain GL calls on handles this test owns.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glLinkProgram(p);
        glDeleteShader(vs);
        glDeleteShader(fs);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok == 1 {
            return Ok(p);
        }
        let mut log = [0 as c_char; 2048];
        glGetProgramInfoLog(p, 2048, core::ptr::null_mut(), log.as_mut_ptr());
        glDeleteProgram(p);
        Err(format!("link: {}", CStr::from_ptr(log.as_ptr()).to_string_lossy()))
    }
}

fn programiv(p: GLuint, pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: plain GL call; one value.
    unsafe { glGetProgramiv(p, pname, &mut v) };
    v
}

/// How many struct-array uniforms the vertex shader declares.
const UNIFORMS: usize = 6;

/// How many constants each element is compared with: the program grows, the
/// uniform count (the 384-vector limit) does not.
const COMPARES: usize = 2;

/// The vertex shader: `UNIFORMS` uniforms of a struct that holds a mat3[3]
/// and a mat4[5], every element compared in line with a constant and the
/// results summed into one varying.
fn vertex_source() -> String {
    let mut s = String::from(
        "#version 300 es\n\
         in highp vec4 a_position;\n\
         out mediump float v_vtxOut;\n\
         struct Inner { mediump mat3 m0[3]; mediump mat4 m1[5]; mediump float f; };\n",
    );
    for i in 0..UNIFORMS {
        s.push_str(&format!("uniform Inner u{i}[2];\n"));
    }
    s.push_str("void main()\n{\n\tgl_Position = a_position;\n\tmediump float r = 0.0;\n");
    for i in 0..UNIFORMS {
        for e in 0..2 {
            for (k, c) in (0..3).flat_map(|k| (0..COMPARES).map(move |c| (k, c))) {
                let v = (i * 7 + e * 3 + k + c) % 5;
                s.push_str(&format!(
                    "\tr += (u{i}[{e}].m0[{k}] == mat3({v}.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, {v}.5)) ? 1.0 : 0.0;\n"
                ));
            }
            for (k, c) in (0..5).flat_map(|k| (0..COMPARES).map(move |c| (k, c))) {
                let v = (i * 5 + e * 2 + k + c) % 7;
                s.push_str(&format!(
                    "\tr += (u{i}[{e}].m1[{k}] == mat4({v}.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, {v}.5)) ? 1.0 : 0.0;\n"
                ));
            }
            s.push_str(&format!("\tr += u{i}[{e}].f;\n"));
        }
    }
    s.push_str("\tv_vtxOut = r;\n}\n");
    s
}

const FRAGMENT: &str = "#version 300 es\n\
    in mediump float v_vtxOut;\n\
    layout(location = 0) out mediump vec4 dEQP_FragColor;\n\
    void main()\n{\n\tdEQP_FragColor = vec4(v_vtxOut);\n}\n";

/// The pair compiles and links, nothing is left in the GL error state, and
/// the active uniform list is whole.
#[test]
fn large_uniform_footprint_compiles_and_links() {
    let _g = context();
    let vs = vertex_source();
    assert!(vs.len() > 10_000, "the generated shader is of the dEQP cases' size");
    let p = program(&vs, FRAGMENT).unwrap_or_else(|e| panic!("uniform footprint: {e}"));
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glGetError(), GL_NO_ERROR);
        glUseProgram(p);
        assert_eq!(glGetError(), GL_NO_ERROR, "glUseProgram of the linked program");
        glUseProgram(0);
    }
    // Every element's members are live: one active uniform per member of
    // each array element.
    let n = programiv(p, GL_ACTIVE_UNIFORMS);
    assert!(n >= UNIFORMS as GLint, "active uniforms: {n}");
    // SAFETY: plain GL call on the program this test made.
    unsafe { glDeleteProgram(p) };
}
