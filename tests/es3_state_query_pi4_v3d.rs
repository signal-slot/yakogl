// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 4's `functional.state_query` rows (26 Fail at b1b5b845, image SQ of
//! the Pi 4 slices, `slices.py state --board pi4 --set gles3`), pinned on the host on the V3D build.
//! HOST-ONLY: these are API verdicts, no device was involved.
//!
//! The 26 rows split as follows (host dEQP `MODULE=gles3 GPU=v3d
//! tools/cts/host-deqp-run.sh state_query`, 946 cases: 931 Pass, 9
//! NotSupported (`indexed`, the extension is not advertised), 6 Fail):
//!
//! - fixed since b1b5b845, 16 + 1 + 1 + 2 rows, pinned below:
//!   `integers.compressed_texture_formats_*` 3 (ETC1 + the ten ETC2/EAC,
//!   `93bca01`), `integers.max_varying_{vectors,components}`,
//!   `max_fragment_input_components`, `max_vertex_output_components`, each in
//!   its `_getfloat` and `_getinteger64` form, 8 (`6581f22b`, `d17f4362`,
//!   `201e03be`), `integers64.max_combined_{vertex,fragment}_uniform_components`
//!   and `max_uniform_block_size` in the two forms, 6 (`753dedbf`),
//!   `rbo.renderbuffer_component_size_color` 1 (the stored widths of
//!   float and RGB10_A2 renderbuffers), `shader.program_binary` 1
//!   (`5e94999a2`, `ab8b7cbf6`: a linked program has a binary and one
//!   format), `shader.program_active_uniform_types` 1 (`8ae0a44be`:
//!   `textureSize` of 3D and array samplers);
//! - RC14, not touched here (plan #368): `integers.max_draw_buffers_*` and
//!   `max_color_attachments_*` in the `_getfloat` and `_getinteger64` forms, 4;
//! - not touched here (plan #339): `integers.max_samples_getfloat` and
//!   `_getinteger64`, 2 (`GL_MAX_SAMPLES` 1, ES 3.0 needs 4).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_state_query_pi4_v3d
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-v3d", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::Once;
use yakogl::backend::{GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::es3::glGetProgramBinary;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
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
    name: c"es3-state-query-pi4-v3d".as_ptr() as *const c_char,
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

/// The context, made once; the guard keeps the tests of this file off the
/// library (single-threaded by contract) one at a time.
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

/* ---- queries, each clearing the error first ------------------------------ */

/// Up to `STATE_VALUES`-many values; G3 list pnames write at most
/// `COMPRESSED_FORMATS.len()` + the four-value pnames.
struct Q;

impl Q {
    /// The error of one command, cleared before and read after.
    fn error_clear() {
        // SAFETY: plain GL call.
        unsafe { while glGetError() != GL_NO_ERROR {} }
    }
    fn error() -> GLenum {
        // SAFETY: plain GL call.
        unsafe { glGetError() }
    }
    /// The value(s) glGetIntegerv answers for pname, cleared first.
    fn i(pname: GLenum) -> Vec<i64> {
        Self::error_clear();
        let mut v = [i32::MIN; 16];
        // SAFETY: room for the widest pname (the compressed-format list: eleven).
        unsafe { glGetIntegerv(pname, v.as_mut_ptr()) };
        assert_ne!(v[0], i32::MIN, "glGetIntegerv(0x{pname:x}) wrote nothing");
        v.iter().take_while(|x| **x != i32::MIN).map(|&x| i64::from(x)).collect()
    }
    /// The value(s) glGetFloatv answers; slots the pname does not write
    /// keep the NaN sentinel, so the count is observable.
    fn f(pname: GLenum) -> Vec<f64> {
        Self::error_clear();
        let mut f = [f32::NAN; 16];
        // SAFETY: the widest pname writes eleven values (the format list);
        // room for eight.
        unsafe { glGetFloatv(pname, f.as_mut_ptr()) };
        let out: Vec<f64> = f.iter().map(|&x| f64::from(x)).take_while(|x| !x.is_nan()).collect();
        assert!(!out.is_empty(), "glGetFloatv(0x{pname:x}) wrote nothing");
        out
    }
    /// The value(s) glGetInteger64v answers.
    fn i64(pname: GLenum) -> Vec<i64> {
        Self::error_clear();
        let mut v = [i64::MIN; 16];
        // SAFETY: as for glGetIntegerv.
        unsafe { glGetInteger64v(pname, v.as_mut_ptr()) };
        assert_ne!(v[0], i64::MIN, "glGetInteger64v(0x{pname:x}) wrote nothing");
        v.iter().take_while(|x| **x != i64::MIN).copied().collect()
    }
    /// The single value of a one-value pname, via glGetIntegerv.
    fn one(pname: GLenum) -> i64 {
        let v = Self::i(pname);
        assert_eq!(v.len(), 1, "0x{pname:x}: expected one value");
        v[0]
    }
}

/* ---- the limit rows: one value, three query forms -------------------------- */

/// Every limit of the fixed rows, with the value the V3D answers (each at or
/// above its ES 3.0 minimum, tables 6.29-6.33).
const LIMITS: [(&str, GLenum, i64, i64); 7] = [
    ("MAX_VARYING_VECTORS", GL_MAX_VARYING_VECTORS, 15, 15),
    ("MAX_VARYING_COMPONENTS", GL_MAX_VARYING_COMPONENTS, 60, 60),
    ("MAX_FRAGMENT_INPUT_COMPONENTS", GL_MAX_FRAGMENT_INPUT_COMPONENTS, 60, 60),
    ("MAX_VERTEX_OUTPUT_COMPONENTS", GL_MAX_VERTEX_OUTPUT_COMPONENTS, 64, 64),
    ("MAX_UNIFORM_BLOCK_SIZE", GL_MAX_UNIFORM_BLOCK_SIZE, 16_384, 16_384),
    ("MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS", GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS, 50_688, 50_688),
    ("MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS", GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS, 50_688, 50_688),
];

/// `state_query.integers.max_varying_*`, `max_fragment_input_components`,
/// `max_vertex_output_components` and `integers64.max_*` (the `_getfloat`,
/// `_getinteger64` and `_getinteger` forms).
#[test]
fn the_varying_and_uniform_block_limits_answer_alike_in_all_three_forms() {
    let _lib = context();
    for (name, pname, value, min) in LIMITS {
        assert_eq!(Q::i(pname), [value], "{name} (glGetIntegerv)");
        assert_eq!(Q::error(), GL_NO_ERROR, "{name}");
        assert_eq!(Q::f(pname), [value as f64], "{name} (glGetFloatv)");
        assert_eq!(Q::error(), GL_NO_ERROR, "{name}");
        assert_eq!(Q::i64(pname), [value], "{name} (glGetInteger64v)");
        assert_eq!(Q::error(), GL_NO_ERROR, "{name}");
        assert!(value >= min, "{name} below the ES 3.0 minimum");
    }
    // the ES 3.0 minima themselves (dEQP's implementation_limits floor)
    assert!(Q::one(GL_MAX_VARYING_VECTORS) >= 15);
    assert!(Q::one(GL_MAX_VARYING_COMPONENTS) >= 60);
    assert!(Q::one(GL_MAX_FRAGMENT_INPUT_COMPONENTS) >= 60);
    assert!(Q::one(GL_MAX_VERTEX_OUTPUT_COMPONENTS) >= 64);
    assert!(Q::one(GL_MAX_UNIFORM_BLOCK_SIZE) >= 16_384);
    assert!(Q::one(GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS) >= 50_176);
    assert!(Q::one(GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS) >= 50_048);
}

/// `state_query.integers.compressed_texture_formats_{getinteger,getfloat,
/// getinteger64}`: the count and the list agree and answer the same in the
/// three forms.
#[test]
fn the_compressed_format_list_answers_alike_in_all_three_forms() {
    let _lib = context();
    let n = Q::one(GL_NUM_COMPRESSED_TEXTURE_FORMATS);
    assert_eq!(n, 11, "ETC1 and the ten ETC2/EAC formats");
    let i = Q::i(GL_COMPRESSED_TEXTURE_FORMATS);
    assert_eq!(i.len() as i64, n);
    assert_eq!(Q::f(GL_COMPRESSED_TEXTURE_FORMATS), i.iter().map(|&x| x as f64).collect::<Vec<_>>());
    assert_eq!(Q::i64(GL_COMPRESSED_TEXTURE_FORMATS), i);
    assert_eq!(Q::error(), GL_NO_ERROR);
}

/* ---- state_query.rbo.renderbuffer_component_size_color --------------------- */

#[test]
fn a_colour_renderbuffer_reports_at_least_the_widths_of_its_format() {
    let _lib = context();
    // (internal format, minimum widths r, g, b, a; an absent channel is 0)
    let rows: [(GLenum, [i32; 4]); 12] = [
        (GL_RGBA4, [4, 4, 4, 4]),
        (GL_RGB5_A1, [5, 5, 5, 1]),
        (GL_RGB565, [5, 6, 5, 0]),
        (GL_RGBA8, [8, 8, 8, 8]),
        (GL_RGB8, [8, 8, 8, 0]),
        (GL_RG8, [8, 8, 0, 0]),
        (GL_R8, [8, 0, 0, 0]),
        (GL_RGB10_A2, [10, 10, 10, 2]),
        (GL_RGBA8I, [8, 8, 8, 8]),
        (GL_RGBA16UI, [16, 16, 16, 16]),
        (GL_RGBA32I, [32, 32, 32, 32]),
        (GL_SRGB8_ALPHA8, [8, 8, 8, 8]),
    ];
    let sizes =
        [GL_RENDERBUFFER_RED_SIZE, GL_RENDERBUFFER_GREEN_SIZE, GL_RENDERBUFFER_BLUE_SIZE, GL_RENDERBUFFER_ALPHA_SIZE];
    let mut rb: GLuint = 0;
    // SAFETY: plain GL calls on a renderbuffer made here.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        for (format, want) in rows {
            Q::error_clear();
            glRenderbufferStorage(GL_RENDERBUFFER, format, 4, 4);
            assert_eq!(Q::error(), GL_NO_ERROR, "storage 0x{format:x}");
            for (k, pname) in sizes.iter().enumerate() {
                let mut got: GLint = -1;
                glGetRenderbufferParameteriv(GL_RENDERBUFFER, *pname, &mut got);
                assert_eq!(Q::error(), GL_NO_ERROR, "0x{format:x} size {k}");
                // an absent channel is not checked: dEQP asks only the
                // present ones (RGB565 reads its alpha as 8, a stored RGBA8)
                assert!(got >= want[k], "0x{format:x}: channel {k} is {got}, needs {}", want[k]);
            }
        }
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        glDeleteRenderbuffers(1, &rb);
    }
}

/* ---- state_query.shader.program_binary, program_active_uniform_types ------- */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = std::ffi::CString::new(text).unwrap();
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

fn link(vs: &str, fs: &str) -> GLuint {
    let v = shader(GL_VERTEX_SHADER, vs);
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";

#[test]
fn a_linked_program_has_a_binary_and_one_format() {
    let _lib = context();
    assert_eq!(Q::one(GL_NUM_PROGRAM_BINARY_FORMATS), 1);
    assert_eq!(Q::i(GL_PROGRAM_BINARY_FORMATS).len(), 1);
    let p = link(VS, "#version 300 es\nprecision mediump float;\nout vec4 c;\nvoid main() { c = vec4(1.0); }\n");
    // SAFETY: plain GL calls.
    unsafe {
        let mut len: GLint = -1;
        glGetProgramiv(p, GL_PROGRAM_BINARY_LENGTH, &mut len);
        assert!(len > 0, "a linked program has a binary, length {len}");
        let mut got: GLsizei = -1;
        let mut format: GLenum = 0;
        let mut buf = vec![0u8; len as usize];
        glGetProgramBinary(p, len, &mut got, &mut format, buf.as_mut_ptr() as *mut c_void);
        assert_eq!(got, len);
        assert_eq!(i64::from(format), Q::i(GL_PROGRAM_BINARY_FORMATS)[0]);
        assert_eq!(Q::error(), GL_NO_ERROR);
    }
}

/// dEQP's fragment shader of one uniform type uses the uniform; the 3D and
/// array samplers read `textureSize` and a look-up (refused by the b1b5b845
/// image: `NotYet("textureSize of a 3D or array sampler")`).
#[test]
fn programs_with_3d_and_array_sampler_uniforms_link_and_list_their_types() {
    let _lib = context();
    let rows: [(&str, GLenum, &str); 8] = [
        ("sampler3D", GL_SAMPLER_3D, "vec4(texture(u, vec3(0.5)).x + float(textureSize(u, 0).x))"),
        ("sampler2DArray", GL_SAMPLER_2D_ARRAY, "vec4(texture(u, vec3(0.5)).x + float(textureSize(u, 0).z))"),
        ("isampler3D", GL_INT_SAMPLER_3D, "vec4(texture(u, vec3(0.5)).x + textureSize(u, 0).x)"),
        ("usampler3D", GL_UNSIGNED_INT_SAMPLER_3D, "vec4(texture(u, vec3(0.5)).x + uint(textureSize(u, 0).x))"),
        ("isampler2DArray", GL_INT_SAMPLER_2D_ARRAY, "vec4(texture(u, vec3(0.5)).x + textureSize(u, 0).z)"),
        (
            "usampler2DArray",
            GL_UNSIGNED_INT_SAMPLER_2D_ARRAY,
            "vec4(texture(u, vec3(0.5)).x + uint(textureSize(u, 0).z))",
        ),
        (
            "sampler2DArrayShadow",
            GL_SAMPLER_2D_ARRAY_SHADOW,
            "vec4(texture(u, vec4(0.5)) + float(textureSize(u, 0).z))",
        ),
        ("samplerCube", GL_SAMPLER_CUBE, "vec4(texture(u, vec3(0.5)).x + float(textureSize(u, 0).x))"),
    ];
    for (ty, want, expr) in rows {
        let fs = format!(
            "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler3D;\nprecision highp sampler2DArray;\nuniform highp {ty} u;\nout vec4 c;\nvoid main() {{ c = {expr}; }}\n"
        );
        let p = link(VS, &fs);
        // SAFETY: plain GL calls; the name buffer is large enough.
        unsafe {
            let mut n: GLint = 0;
            glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n);
            assert_eq!(n, 1, "{ty}");
            let (mut len, mut size, mut kind): (GLsizei, GLint, GLenum) = (0, 0, 0);
            let mut name = [0 as c_char; 16];
            glGetActiveUniform(p, 0, 16, &mut len, &mut size, &mut kind, name.as_mut_ptr());
            assert_eq!((kind, size, len), (want, 1, 1), "{ty}");
        }
    }
}
