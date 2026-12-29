// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! The GC7000UL's (`gpu-vivante`) answers to the limit queries of the
//! dEQP-GLES3 implementation_limits and state_query cases (the output
//! component limit below was 60 until cda8bef24), read through the GL entry points dEQP calls: glGetIntegerv,
//! glGetInteger64v, glGetFloatv and glGetBooleanv.
//!
//! `GL_MAX_VERTEX_OUTPUT_COMPONENTS` is 64, ES 3.0's minimum (table 6.31;
//! es3fIntegerStateQueryTests.cpp and es3fImplementationLimitTests.cpp ask
//! at least 64), while `GL_MAX_VARYING_VECTORS` stays 15 and the varying and
//! fragment input components 60 (src/core/gl_limits.rs). The 64 is what the
//! code generator honours: a vertex shader has up to `SHC_VIV_MAX_IO` (16)
//! output rows beside gl_Position, so sixteen vec4 outputs compile and link
//! while the fragment shader reads fifteen, and a seventeenth vec4 output is
//! refused (abi.rs `io_list`, `AbiError::TooManyIo`). Mesa's etnaviv answers
//! the same way: `max_vs_outputs * 4` vertex output components, varyings at
//! most `max_vs_outputs - 1` (Mesa 26.2.1 etnaviv_screen.c:181, :963-968).
//! tests/es3_gc_vout64.rs draws the 64-component program through the real
//! back end and runs both programs on the interpreter.
//!
//! The family's other cases are held here at the values dEQP checks:
//! `GL_MAX_UNIFORM_BLOCK_SIZE` at least 16384, each stage's
//! `GL_MAX_COMBINED_*_UNIFORM_COMPONENTS` at least its blocks' dwords plus
//! its default block's components, the compressed formats listing ES 3.0's
//! ten ETC2/EAC formats with `GL_NUM_COMPRESSED_TEXTURE_FORMATS` their
//! number, and an implementation colour read format and type.
//!
//! The host does not run silicon: what the GC7000UL draws with sixteen
//! outputs is the X2's measurement (issue #24).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_rc10_limits
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::YakoglBackend;
use yakogl::gl::consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::yakogl_backend_vivante;

/* ---- a context on the host: the smallest OSAL that makes one -------------- */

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

/// A copy of the Vivante table that draws nothing: only queries, compiles
/// and links run here. Copied rather than written out, so the table's
/// fields are the back end's own.
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.name = c"gc-rc10-limits".as_ptr() as *const c_char;
        t.init = Some(b_init);
        t.draw = None;
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/// One context for the whole file; the tests take turns on it and on the
/// compiler (one arena, not reentrant).
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = table();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL call.
    unsafe { while glGetError() != GL_NO_ERROR {} }
    g
}

/* ---- the four query forms ------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

fn geti(p: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: a single-valued pname and a real output.
    unsafe { glGetIntegerv(p, &mut v) };
    no_error(&format!("glGetIntegerv({p:#x})"));
    v
}

fn geti64(p: GLenum) -> GLint64 {
    let mut v: GLint64 = -1;
    // SAFETY: a single-valued pname and a real output.
    unsafe { glGetInteger64v(p, &mut v) };
    no_error(&format!("glGetInteger64v({p:#x})"));
    v
}

fn getf(p: GLenum) -> GLfloat {
    let mut v: GLfloat = -1.0;
    // SAFETY: a single-valued pname and a real output.
    unsafe { glGetFloatv(p, &mut v) };
    no_error(&format!("glGetFloatv({p:#x})"));
    v
}

fn getb(p: GLenum) -> GLboolean {
    let mut v: GLboolean = 0xff;
    // SAFETY: a single-valued pname and a real output.
    unsafe { glGetBooleanv(p, &mut v) };
    no_error(&format!("glGetBooleanv({p:#x})"));
    v
}

/// `p` answers `want` in every form dEQP reads it in.
fn answers(name: &str, p: GLenum, want: i64) {
    assert_eq!(i64::from(geti(p)), want, "{name} glGetIntegerv");
    assert_eq!(geti64(p), want, "{name} glGetInteger64v");
    assert_eq!(getf(p), want as f32, "{name} glGetFloatv");
    assert_eq!(getb(p), u8::from(want != 0), "{name} glGetBooleanv");
}

/* ---- programs ------------------------------------------------------------- */

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// The shader compiled: Ok(name) or Err(info log).
fn shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            return Ok(s);
        }
        let mut log = [0 as c_char; 1024];
        glGetShaderInfoLog(s, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
        glDeleteShader(s);
        Err(text_of(&log))
    }
}

/// The two sources compiled and linked: Ok(()) or Err(info log). The program
/// is deleted either way.
fn link(vs: &str, fs: &str) -> Result<(), String> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex shader: {e}"))?;
    let f = match shader(GL_FRAGMENT_SHADER, fs) {
        Ok(f) => f,
        Err(e) => {
            // SAFETY: plain GL call on the shader made above.
            unsafe { glDeleteShader(v) };
            panic!("fragment shader: {e}\n{fs}");
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0 as c_char; 1024];
        glGetProgramInfoLog(p, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
        glDeleteProgram(p);
        if ok == 1 {
            Ok(())
        } else {
            Err(text_of(&log))
        }
    }
}

/// A vertex shader writing `n` vec4 outputs `v0..v<n>` beside gl_Position,
/// and a fragment shader summing the first `reads` of them.
fn sources(n: usize, reads: usize) -> (String, String) {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_pos;\n");
    let mut fs = String::from("#version 300 es\nprecision highp float;\nlayout(location = 0) out highp vec4 o;\n");
    for i in 0..n {
        vs += &format!("out highp vec4 v{i};\n");
    }
    for i in 0..reads {
        fs += &format!("in highp vec4 v{i};\n");
    }
    vs += "void main() {\n    gl_Position = a_pos;\n";
    for i in 0..n {
        vs += &format!("    v{i} = a_pos * {}.0 + vec4({i}.0);\n", i + 1);
    }
    vs += "}\n";
    fs += "void main() {\n    vec4 s = vec4(0.0);\n";
    for i in 0..reads {
        fs += &format!("    s += v{i};\n");
    }
    fs += "    o = s;\n}\n";
    (vs, fs)
}

/* ---- the tests ------------------------------------------------------------ */

/// es3fIntegerStateQueryTests.cpp max_vertex_output_components_* and
/// es3fImplementationLimitTests.cpp max_vertex_output_components: 64, and
/// the varyings beside it at ES 3.0's 15 vectors.
#[test]
fn the_vertex_outputs_are_es3s_sixty_four_and_the_varyings_fifteen() {
    let _g = context();
    answers("MAX_VERTEX_OUTPUT_COMPONENTS", GL_MAX_VERTEX_OUTPUT_COMPONENTS, 64);
    answers("MAX_VARYING_VECTORS", GL_MAX_VARYING_VECTORS, 15);
    answers("MAX_VARYING_COMPONENTS", GL_MAX_VARYING_COMPONENTS, 60);
    answers("MAX_FRAGMENT_INPUT_COMPONENTS", GL_MAX_FRAGMENT_INPUT_COMPONENTS, 60);
}

/// The shader's built-in constants are the queries divided by four
/// (ES 3.00 section 7.3): a vertex shader that sizes an array by
/// gl_MaxVertexOutputVectors and indexes element 15 compiles, one indexing
/// element 16 does not.
#[test]
fn the_shaders_vertex_output_vectors_are_sixteen() {
    let _g = context();
    let vs = |k: usize| {
        format!(
            "#version 300 es\nin highp vec4 a_pos;\nvoid main() {{\n    highp vec4 a[gl_MaxVertexOutputVectors];\n    \
             a[{k}] = a_pos;\n    gl_Position = a[{k}];\n}}\n"
        )
    };
    shader(GL_VERTEX_SHADER, &vs(15)).unwrap_or_else(|e| panic!("element 15 of gl_MaxVertexOutputVectors: {e}"));
    assert!(shader(GL_VERTEX_SHADER, &vs(16)).is_err(), "gl_MaxVertexOutputVectors is 16, element 16 is out of range");
}

/// The 64 is what the GC7000 code generator honours: sixteen vec4 outputs
/// beside gl_Position link while the fragment shader reads fifteen; a
/// seventeenth is refused.
#[test]
fn sixteen_vec4_outputs_link_and_seventeen_are_refused() {
    let _g = context();
    let (vs, fs) = sources(16, 15);
    link(&vs, &fs).unwrap_or_else(|e| panic!("16 vec4 outputs, 15 read: {e}"));
    let (vs, fs) = sources(17, 15);
    assert!(link(&vs, &fs).is_err(), "17 vec4 outputs are 68 components, more than the 64 reported");
}

/// es3fImplementationLimitTests.cpp max_uniform_block_size and
/// max_combined_{vertex,fragment}_uniform_components, and the integers64
/// group's forms of them: the block size at least 16384, and each combined
/// count at least the stage's blocks in dwords plus its default block.
#[test]
fn the_uniform_block_limits_meet_es3s_combined_rule() {
    let _g = context();
    let block = geti64(GL_MAX_UNIFORM_BLOCK_SIZE);
    assert!(block >= 16384, "MAX_UNIFORM_BLOCK_SIZE {block}");
    for (name, combined, blocks, components) in [
        (
            "vertex",
            GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS,
            GL_MAX_VERTEX_UNIFORM_BLOCKS,
            GL_MAX_VERTEX_UNIFORM_COMPONENTS,
        ),
        (
            "fragment",
            GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS,
            GL_MAX_FRAGMENT_UNIFORM_BLOCKS,
            GL_MAX_FRAGMENT_UNIFORM_COMPONENTS,
        ),
    ] {
        let want = i64::from(geti(blocks)) * block / 4 + i64::from(geti(components));
        let got = geti64(combined);
        assert!(got >= want, "{name}: MAX_COMBINED_*_UNIFORM_COMPONENTS {got} < {want}");
        assert_eq!(i64::from(geti(combined)), got.min(i64::from(i32::MAX)), "{name}: glGetIntegerv");
    }
}

/// es3fImplementationLimitTests.cpp compressed_texture_formats and
/// num_compressed_texture_formats: the list holds ES 3.0's ten ETC2/EAC
/// formats and its length is GL_NUM_COMPRESSED_TEXTURE_FORMATS.
#[test]
fn the_compressed_formats_list_es3s_ten() {
    let _g = context();
    let n = geti(GL_NUM_COMPRESSED_TEXTURE_FORMATS);
    assert!(n >= 10, "NUM_COMPRESSED_TEXTURE_FORMATS {n}");
    let mut list = vec![-1 as GLint; n as usize + 1];
    // SAFETY: room for the n values the query writes and one more.
    unsafe { glGetIntegerv(GL_COMPRESSED_TEXTURE_FORMATS, list.as_mut_ptr()) };
    no_error("glGetIntegerv(GL_COMPRESSED_TEXTURE_FORMATS)");
    assert_eq!(list[n as usize], -1, "the list is NUM_COMPRESSED_TEXTURE_FORMATS long");
    list.truncate(n as usize);
    for f in [
        GL_COMPRESSED_R11_EAC,
        GL_COMPRESSED_SIGNED_R11_EAC,
        GL_COMPRESSED_RG11_EAC,
        GL_COMPRESSED_SIGNED_RG11_EAC,
        GL_COMPRESSED_RGB8_ETC2,
        GL_COMPRESSED_SRGB8_ETC2,
        GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2,
        GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2,
        GL_COMPRESSED_RGBA8_ETC2_EAC,
        GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC,
    ] {
        assert!(list.contains(&(f as GLint)), "{f:#x} is not in GL_COMPRESSED_TEXTURE_FORMATS {list:x?}");
    }
}

/// es3fIntegerStateQueryTests.cpp implementation_color_read_*: a format and
/// a type glReadPixels takes beside RGBA/UNSIGNED_BYTE, answered without an
/// error in each form.
#[test]
fn the_implementation_colour_read_is_a_readable_pair() {
    let _g = context();
    let format = geti(GL_IMPLEMENTATION_COLOR_READ_FORMAT) as GLenum;
    let ty = geti(GL_IMPLEMENTATION_COLOR_READ_TYPE) as GLenum;
    assert!(
        [GL_RGBA, GL_RGBA_INTEGER, GL_RGB, GL_RGB_INTEGER, GL_RG, GL_RG_INTEGER, GL_RED, GL_RED_INTEGER, GL_ALPHA]
            .contains(&format),
        "IMPLEMENTATION_COLOR_READ_FORMAT {format:#x}"
    );
    assert!(
        [
            GL_UNSIGNED_BYTE,
            GL_BYTE,
            GL_UNSIGNED_SHORT,
            GL_SHORT,
            GL_UNSIGNED_INT,
            GL_INT,
            GL_HALF_FLOAT,
            GL_FLOAT,
            GL_UNSIGNED_SHORT_5_6_5,
            GL_UNSIGNED_SHORT_4_4_4_4,
            GL_UNSIGNED_SHORT_5_5_5_1,
            GL_UNSIGNED_INT_2_10_10_10_REV,
            GL_UNSIGNED_INT_10F_11F_11F_REV,
            GL_UNSIGNED_INT_5_9_9_9_REV,
        ]
        .contains(&ty),
        "IMPLEMENTATION_COLOR_READ_TYPE {ty:#x}"
    );
    for p in [GL_IMPLEMENTATION_COLOR_READ_FORMAT, GL_IMPLEMENTATION_COLOR_READ_TYPE] {
        let v = i64::from(geti(p));
        assert_eq!(geti64(p), v, "{p:#x} glGetInteger64v");
        assert_eq!(getf(p), v as f32, "{p:#x} glGetFloatv");
        assert_eq!(getb(p), u8::from(v != 0), "{p:#x} glGetBooleanv");
    }
}
