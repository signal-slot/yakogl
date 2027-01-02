// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Completeness of GL_R32F and the sized depth formats under a LINEAR filter
//! (ES 3.0.6 section 3.8.13). GL_R32F is not filterable, and neither is a
//! sized depth format with TEXTURE_COMPARE_MODE NONE: such a texture is
//! complete only with NEAREST magnification and a NEAREST or
//! NEAREST_MIPMAP_NEAREST minification. Asked of the draw's binding in the
//! vertex and the fragment stage, and of transform feedback, which samples
//! the vertex shader's textures itself. The filters and the compare mode are
//! a bound sampler object's in place of the texture's. Depth with a compare
//! mode and an unsized depth texture stay complete.
//!
//! Not built under `report-es2`: the ES 2.0 report keeps its answers.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_linear_completeness
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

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

/// `incomplete` of the last draw's first binding: [vertex, fragment].
static LAST: Mutex<Option<[u8; 2]>> = Mutex::new(None);

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a whole draw.
    let d = unsafe { &*d };
    assert_eq!((d.num_vs_textures, d.num_textures), (1, 1), "one binding a stage");
    *LAST.lock().unwrap() = Some([d.vs_textures[0].incomplete, d.textures[0].incomplete]);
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
    name: c"es3-linear-completeness".as_ptr() as *const c_char,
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
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glBindSampler(0, 0);
        glActiveTexture(GL_TEXTURE0);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn no_error(what: &str) {
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: one NUL-terminated source; the log buffer has the length given.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text}");
        s
    }
}

/// Link `vs` and `fs`, capturing `v` when `capture`; current on return.
fn program(vs: &str, fs: &str, capture: bool) -> GLuint {
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        if capture {
            let names = [c"v".as_ptr() as *const c_char];
            glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs}\n{fs}");
        glUseProgram(p);
        p
    }
}

/// A sampler type and the coordinate a look-up of it takes.
#[derive(Clone, Copy)]
struct Kind {
    target: GLenum,
    sampler: &'static str,
    coord: &'static str,
}

const D2: Kind = Kind { target: GL_TEXTURE_2D, sampler: "sampler2D", coord: "vec2(0.5)" };
const D3: Kind = Kind { target: GL_TEXTURE_3D, sampler: "sampler3D", coord: "vec3(0.5)" };
const CUBE: Kind = Kind { target: GL_TEXTURE_CUBE_MAP, sampler: "samplerCube", coord: "vec3(1.0, 0.0, 0.0)" };
const ARRAY: Kind = Kind { target: GL_TEXTURE_2D_ARRAY, sampler: "sampler2DArray", coord: "vec3(0.5, 0.5, 0.0)" };

const SHADOW_D2: Kind = Kind { target: GL_TEXTURE_2D, sampler: "sampler2DShadow", coord: "vec3(0.5)" };
const SHADOW_CUBE: Kind =
    Kind { target: GL_TEXTURE_CUBE_MAP, sampler: "samplerCubeShadow", coord: "vec4(1.0, 0.0, 0.0, 0.5)" };
const SHADOW_ARRAY: Kind =
    Kind { target: GL_TEXTURE_2D_ARRAY, sampler: "sampler2DArrayShadow", coord: "vec4(0.5, 0.5, 0.0, 0.5)" };

/// A program sampling a `k` on unit 0 in both stages.
fn both_stages(k: Kind) -> GLuint {
    let Kind { sampler, coord, .. } = k;
    let shadow = sampler.ends_with("Shadow");
    let look = |name: &str| {
        if shadow {
            format!("vec4(texture({name}, {coord}))")
        } else {
            format!("texture({name}, {coord})")
        }
    };
    let head = format!("#version 300 es\nprecision highp float;\nprecision highp {sampler};\n");
    let vs = format!(
        "{head}uniform {sampler} tv;\nout vec4 c;\nvoid main() {{ c = {}; gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }}\n",
        look("tv")
    );
    let fs =
        format!("{head}uniform {sampler} tf;\nin vec4 c;\nout vec4 o;\nvoid main() {{ o = c + {}; }}\n", look("tf"));
    program(&vs, &fs, false)
}

/// Draw with `p` and what came of the two bindings: [vertex, fragment].
fn incomplete(p: GLuint) -> [u8; 2] {
    *LAST.lock().unwrap() = None;
    // SAFETY: plain GL calls; no vertex array is read.
    unsafe {
        glUseProgram(p);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    no_error("draw");
    LAST.lock().unwrap().expect("the draw reached the back end")
}

/// A one-level immutable texture of `format` bound to `k`'s target on unit 0.
fn storage(k: Kind, format: GLenum) -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls; one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(k.target, t);
        if k.target == GL_TEXTURE_3D || k.target == GL_TEXTURE_2D_ARRAY {
            glTexStorage3D(k.target, 1, format, 4, 4, 2);
        } else {
            glTexStorage2D(k.target, 1, format, 4, 4);
        }
    }
    no_error("storage");
    t
}

fn filters(k: Kind, min: GLenum, mag: GLenum) {
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(k.target, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(k.target, GL_TEXTURE_MAG_FILTER, mag as GLint);
    }
    no_error("filters");
}

fn compare_mode(k: Kind, mode: GLenum) {
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(k.target, GL_TEXTURE_COMPARE_MODE, mode as GLint) };
    no_error("compare mode");
}

/// (min, mag, incomplete) for a format that may only be read NEAREST.
const STATES: [(GLenum, GLenum, u8); 7] = [
    (GL_NEAREST, GL_NEAREST, 0),
    (GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST, 0),
    (GL_LINEAR, GL_NEAREST, 1),
    (GL_NEAREST, GL_LINEAR, 1),
    (GL_LINEAR, GL_LINEAR, 1),
    (GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST, 1),
    (GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST, 1),
];

fn check_nearest_only(k: Kind, format: GLenum) {
    let p = both_stages(k);
    storage(k, format);
    for (min, mag, want) in STATES {
        filters(k, min, mag);
        assert_eq!(incomplete(p), [want; 2], "{} 0x{format:x} min 0x{min:x} mag 0x{mag:x}", k.sampler);
    }
}

const DEPTH: [GLenum; 5] =
    [GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT32F, GL_DEPTH24_STENCIL8, GL_DEPTH32F_STENCIL8];

#[test]
fn r32f_is_read_nearest_only() {
    let _g = context();
    for k in [D2, D3, CUBE, ARRAY] {
        check_nearest_only(k, GL_R32F);
    }
}

#[test]
fn sized_depth_without_compare_is_read_nearest_only() {
    let _g = context();
    for format in DEPTH {
        for k in [D2, CUBE, ARRAY] {
            check_nearest_only(k, format);
        }
    }
}

#[test]
fn sized_depth_with_compare_stays_complete() {
    let _g = context();
    for format in DEPTH {
        for k in [SHADOW_D2, SHADOW_CUBE, SHADOW_ARRAY] {
            let p = both_stages(k);
            storage(k, format);
            compare_mode(k, GL_COMPARE_REF_TO_TEXTURE);
            for (min, mag, _) in STATES {
                filters(k, min, mag);
                /* a one-level immutable texture has its whole chain */
                assert_eq!(incomplete(p), [0; 2], "0x{format:x} {} min 0x{min:x} mag 0x{mag:x}", k.sampler);
            }
        }
    }
}

/// glTexImage2D records the sized format too, and an unsized depth format is
/// not held to the rule.
#[test]
fn teximage_depth_sized_and_unsized() {
    let _g = context();
    let p = both_stages(D2);
    for (internal, type_, want) in [
        (GL_DEPTH_COMPONENT16, GL_UNSIGNED_INT, 1),
        (GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 0),
        (GL_DEPTH24_STENCIL8, GL_UNSIGNED_INT_24_8, 1),
        (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, 0),
    ] {
        let format = if type_ == GL_UNSIGNED_INT_24_8 { GL_DEPTH_STENCIL } else { GL_DEPTH_COMPONENT };
        let mut t = 0;
        // SAFETY: plain GL calls; no texels are read.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 4, 4, 0, format, type_, core::ptr::null());
        }
        no_error("teximage");
        filters(D2, GL_LINEAR, GL_LINEAR);
        assert_eq!(incomplete(p), [want; 2], "internal format 0x{internal:x}");
    }
}

/// A sampler object's filters and compare mode replace the texture's.
#[test]
fn a_sampler_object_decides() {
    let _g = context();
    let p = both_stages(D2);
    let shadow = both_stages(SHADOW_D2);
    let mut s = 0;
    // SAFETY: plain GL calls; one name.
    unsafe { glGenSamplers(1, &mut s) };
    let sampler = |min: GLenum, mag: GLenum, mode: GLenum| {
        // SAFETY: plain GL calls.
        unsafe {
            glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, min as GLint);
            glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, mag as GLint);
            glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, mode as GLint);
            glBindSampler(0, s);
        }
        no_error("sampler");
    };
    for format in [GL_R32F, GL_DEPTH_COMPONENT24] {
        storage(D2, format);
        filters(D2, GL_NEAREST, GL_NEAREST);
        sampler(GL_LINEAR, GL_LINEAR, GL_NONE);
        assert_eq!(incomplete(p), [1; 2], "0x{format:x}: the sampler's LINEAR");
        filters(D2, GL_LINEAR, GL_LINEAR);
        sampler(GL_NEAREST, GL_NEAREST, GL_NONE);
        assert_eq!(incomplete(p), [0; 2], "0x{format:x}: the sampler's NEAREST");
    }
    /* the texture bound is the depth one */
    sampler(GL_LINEAR, GL_LINEAR, GL_COMPARE_REF_TO_TEXTURE);
    assert_eq!(incomplete(shadow), [0; 2], "the sampler compares, the texture does not");
    compare_mode(D2, GL_COMPARE_REF_TO_TEXTURE);
    sampler(GL_LINEAR, GL_LINEAR, GL_NONE);
    assert_eq!(incomplete(p), [1; 2], "the texture compares, the sampler does not");
    // SAFETY: plain GL calls.
    unsafe {
        glBindSampler(0, 0);
        glDeleteSamplers(1, &s);
    }
}

/// The first captured vec4 of one point drawn with `p`.
fn capture(p: GLuint) -> [f32; 4] {
    let mut got = [0.0f32; 4];
    // SAFETY: plain GL calls; the mapping is read inside its 16 bytes.
    unsafe {
        glUseProgram(p);
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, core::ptr::null(), GL_DYNAMIC_READ);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glEnable(GL_RASTERIZER_DISCARD);
        glBeginTransformFeedback(GL_POINTS);
        glDrawArrays(GL_POINTS, 0, 1);
        glEndTransformFeedback();
        glDisable(GL_RASTERIZER_DISCARD);
        let m = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 16, GL_MAP_READ_BIT) as *const f32;
        assert!(!m.is_null(), "mapped");
        got.copy_from_slice(core::slice::from_raw_parts(m, 4));
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
        glDeleteBuffers(1, &b);
    }
    no_error("capture");
    got
}

/// Transform feedback samples on the CPU and holds the same rule.
#[test]
fn transform_feedback_holds_the_rule() {
    let _g = context();
    let head = "#version 300 es\nprecision highp float;\n";
    let fs = format!("{head}out vec4 o;\nvoid main() {{ o = vec4(1.0); }}\n");
    let vs = |decl: &str, look: &str| format!("{head}{decl}out vec4 v;\nvoid main() {{ v = {look}; }}\n");
    let plain = program(&vs("uniform highp sampler2D t;\n", "texture(t, vec2(0.5))"), &fs, true);
    let shadow = program(
        &vs("precision highp sampler2DShadow;\nuniform sampler2DShadow t;\n", "vec4(texture(t, vec3(0.5)))"),
        &fs,
        true,
    );
    let texels = [0.5f32; 16];
    for (internal, format) in [(GL_R32F, GL_RED), (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT)] {
        storage(D2, internal);
        // SAFETY: plain GL calls; 4x4 floats outlive the upload.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 4, 4, format, GL_FLOAT, texels.as_ptr().cast()) };
        no_error("upload");
        filters(D2, GL_NEAREST, GL_NEAREST);
        assert_eq!(capture(plain), [0.5, 0.0, 0.0, 1.0], "0x{internal:x} NEAREST");
        filters(D2, GL_LINEAR, GL_LINEAR);
        assert_eq!(capture(plain), [0.0, 0.0, 0.0, 1.0], "0x{internal:x} LINEAR");
    }
    /* the depth texture is still bound, LINEAR: a sampler object that
     * compares makes it complete (0.5 <= 0.5 passes) */
    let mut s = 0;
    // SAFETY: plain GL calls; one name.
    unsafe {
        glGenSamplers(1, &mut s);
        glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
        glBindSampler(0, s);
    }
    assert_eq!(capture(shadow)[0], 1.0, "the sampler compares");
    // SAFETY: plain GL calls.
    unsafe {
        glBindSampler(0, 0);
        glDeleteSamplers(1, &s);
    }
}
