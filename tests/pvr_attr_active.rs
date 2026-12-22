// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The active attributes of a PowerVR program whose link drops a varying
//! (issue #31408). gl_test case 1 (`uniform`) links a vertex shader that
//! writes `v_color = a_color` with a fragment shader that reads no varying.
//! The PowerVR link compiles the program's vertex shader without the
//! varying the fragment shader does not read (Mesa's `pco_link_nir`, issue
//! #29942), and that code reads no `a_color`. `a_color` is still an active
//! attribute of the program: ES 2.0 section 2.10.4 calls a generic attribute
//! active when "it may be accessed when the shader is executed", GLSL ES 1.00
//! section 4.3.3 has the vertex shader read it, and an application that
//! linked the pair asks for it by its index (glGetActiveAttrib) and its
//! name (glGetAttribLocation). The program's vertex record is the code's:
//! it fetches only what the code reads.
//!
//! The calls are case 1's: the ES 1.00 twins of its two shaders
//! (driver/tools/pvrlab/gl_test_shaders_es100.h), a link with no binding,
//! then a link with `a_pos` bound to 3, each answered and drawn.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_attr_active
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr"))]

use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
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

/// The `vi_reg` of every attribute row the last draw handed the back end.
static ROWS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let mut rows = ROWS.lock().unwrap();
    rows.clear();
    rows.extend(d.attribs[..(d.num_attribs as usize).min(d.attribs.len())].iter().map(|a| a.vi_reg));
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
    name: c"pvr-attr-active".as_ptr() as *const c_char,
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

/* ---- case 1's shaders (gl_test_shaders_es100.h) ----------------------------- */

const PASSTHROUGH_VS: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    attribute vec4 a_color;\n\
    varying vec4 v_color;\n\
    void main() {\n\
        gl_Position = a_pos;\n\
        v_color = a_color;\n\
    }\n";

const UNIFORM_FS: &str = "#version 100\n\
    precision mediump float;\n\
    uniform vec4 u_color;\n\
    void main() { gl_FragColor = u_color; }\n";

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

/// Case 1's program, with `a_pos` bound to `bind_pos` before the link.
fn program(bind_pos: Option<GLuint>) -> GLuint {
    // SAFETY: plain GL calls; NUL-terminated names; a log buffer of the size passed.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, PASSTHROUGH_VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, UNIFORM_FS));
        if let Some(i) = bind_pos {
            glBindAttribLocation(p, i, c"a_pos".as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 512];
        glGetProgramInfoLog(p, 512, core::ptr::null_mut(), log.as_mut_ptr());
        assert_eq!(ok, 1, "the program did not link: {}", CStr::from_ptr(log.as_ptr()).to_string_lossy());
        p
    }
}

/// The program's active attributes as glGetActiveAttrib hands them out,
/// with each one's glGetAttribLocation; no GL error on the way.
fn active(p: GLuint) -> Vec<(String, GLenum, GLint)> {
    // SAFETY: plain GL calls; a name buffer of the size passed.
    unsafe {
        let mut n: GLint = -1;
        glGetProgramiv(p, GL_ACTIVE_ATTRIBUTES, &mut n);
        let mut max_len: GLint = -1;
        glGetProgramiv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH, &mut max_len);
        assert_eq!(max_len, "a_color".len() as GLint + 1, "the longest active name and its NUL");
        let out = (0..n as GLuint)
            .map(|i| {
                let mut nm = [0 as c_char; 32];
                let (mut sz, mut ty) = (0, 0);
                glGetActiveAttrib(p, i, nm.len() as GLsizei, core::ptr::null_mut(), &mut sz, &mut ty, nm.as_mut_ptr());
                assert_eq!(sz, 1);
                let name = CStr::from_ptr(nm.as_ptr()).to_owned();
                let loc = glGetAttribLocation(p, name.as_ptr());
                (name.into_string().unwrap(), ty, loc)
            })
            .collect();
        assert_eq!(glGetError(), GL_NO_ERROR);
        out
    }
}

/// Draw `p` with arrays at the indices given and return the rows the back
/// end was handed.
fn draw(p: GLuint, arrays: &[GLuint]) -> Vec<u8> {
    static VERTS: [f32; 24] = [0.0; 24];
    ROWS.lock().unwrap().clear();
    // SAFETY: plain GL calls; client arrays of 3 vertices, alive (static) across the draw.
    unsafe {
        glUseProgram(p);
        for &i in arrays {
            glVertexAttribPointer(i, 4, GL_FLOAT, 0, 32, VERTS.as_ptr().cast());
            glEnableVertexAttribArray(i);
        }
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        for &i in arrays {
            glDisableVertexAttribArray(i);
        }
        glUseProgram(0);
    }
    ROWS.lock().unwrap().clone()
}

/// Case 1's first program: a_pos at 0 and a_color at 1, both active, though
/// the program's vertex shader stores no v_color and reads no a_color.
#[test]
fn an_attribute_feeding_a_dropped_varying_stays_active() {
    let _g = context();
    let p = program(None);
    let got = active(p);
    assert_eq!(
        got,
        vec![("a_pos".to_string(), GL_FLOAT_VEC4, 0), ("a_color".to_string(), GL_FLOAT_VEC4, 1)],
        "ES 2.0 2.10.4: both attributes the vertex shader reads are active"
    );
    // SAFETY: plain GL calls; NUL-terminated names.
    unsafe {
        assert_eq!(glGetAttribLocation(p, c"nope".as_ptr()), -1);
        /* index 2 is past the active attributes */
        let (mut sz, mut ty) = (0, 0);
        let mut nm = [0 as c_char; 8];
        glGetActiveAttrib(p, 2, nm.len() as GLsizei, core::ptr::null_mut(), &mut sz, &mut ty, nm.as_mut_ptr());
        assert_eq!(glGetError(), GL_INVALID_VALUE);
    }
    let rows = draw(p, &[0, 1]);
    assert!(!rows.is_empty(), "the draw reached the back end");
}

/// Case 1's relink: a_pos bound to 3, a_color where the link puts it (1, the
/// lowest free location), both active; the draw feeds attribute 3.
#[test]
fn a_bound_attribute_beside_one_feeding_a_dropped_varying() {
    let _g = context();
    let p = program(Some(3));
    let got = active(p);
    assert_eq!(got, vec![("a_pos".to_string(), GL_FLOAT_VEC4, 3), ("a_color".to_string(), GL_FLOAT_VEC4, 1)]);
    let rows = draw(p, &[3, 1]);
    assert!(!rows.is_empty(), "the draw reached the back end");
}
