// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tests of program.rs: what they share; each topic is a file of tests/.

use super::*;
use crate::gl::context::MAX_UNIFORM_DWORDS;
use crate::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use crate::shaderc::{ShcAttrib, SHC_ATTRIB_NO_DECL};
use crate::testutil::{MemEvent, TestGl};
use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, Ordering};
use std::boxed::Box;
use std::ffi::CString;
use std::string::String;
use std::vec::Vec;

mod app_pointers;
mod array_of_structs;
mod attach_detach;
mod attribute_locations;
mod blocks_at_draw;
mod float_setters;
mod get_active;
mod get_uniform;
mod get_uniform_conversions;
mod int_setters;
mod layout_location_scan;
mod link;
mod link_attrib_layout;
mod matrices;
mod name_space;
mod objects;
mod program_queries;
mod pure_helpers;
mod refusals;
mod sampler_counts;
mod samplers;
mod setter_checks;
mod setter_errors;
mod status_queries;
mod struct_uniforms;
mod uniform_block_sizes;
mod uniform_budget;
mod uniform_locations;
#[cfg(feature = "shaderc-online")]
mod uniforms_at_draw;
mod upstream_7e76640;
mod upstream_sync;
mod use_program;
#[cfg(feature = "gpu-mali")]
mod vs_for_fs;

fn is_float_type(t: u16) -> bool {
    uniform_class(t).is_some_and(|k| k.base == Base::Float)
}

fn is_int_type(t: u16) -> bool {
    uniform_class(t).is_some_and(|k| k.base != Base::Float)
}

/// Value the uniform blocks are pre-filled with to see what a setter leaves alone (a normal float, so the
/// bit pattern survives being moved around as `f32`).
const SENTINEL: u32 = 0x1234_5678;

fn fresh() -> TestGl {
    TestGl::new(16, 16)
}

/// One shader object compiled from `src`.
#[cfg(feature = "gpu-mali")]
fn compiled(ty: GLenum, src: &str) -> GLuint {
    // SAFETY: plain GL calls on the test's context; a NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let c = CString::new(src).unwrap();
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        assert_eq!(shader_iv(s, GL_COMPILE_STATUS), 1, "{src}");
        s
    }
}

fn decl(name: &str, columns: u8, gl_type: GLenum, active: u8) -> ShcAttribBinding {
    ShcAttribBinding {
        name: util::cname::<32>(name),
        location: SHC_ATTRIB_NO_LOCATION,
        columns,
        gl_type: gl_type as u16,
        active,
        decl: SHC_ATTRIB_NO_DECL,
    }
}

fn uni(name: &str, dword_off: u16, dwords: u16, gl_type: u32, array_len: u16) -> ShcUniform {
    let mut u = ShcUniform { dword_off, dwords, gl_type: gl_type as u16, array_len, inner: 1, ..ShcUniform::ZERO };
    util::set_name(&mut u.name, name.as_bytes());
    u
}

fn sampler(name: &str, binding: u8) -> ShcUniform {
    let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, 1, GL_SAMPLER_2D, 1);
    u.binding = binding;
    u
}

/// Point a stage's reflection at a hand-built (leaked) table.
fn set_table(stage: &mut crate::shaderc::ShcShader, table: Vec<ShcUniform>) {
    let table: &'static [ShcUniform] = Box::leak(table.into_boxed_slice());
    stage.uniforms = table.as_ptr();
    stage.num_uniforms = table.len() as u16;
}

/// A linked, current program whose uniform reflection is replaced by hand-built tables: the offline table has
/// no ivec/mat2/bool uniforms and few arrays, and the setters only look at the reflection.
fn fake_program(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> GLuint {
    fake_program_of(gl, vs, fs, false)
}

fn fake_program_of(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>, offline: bool) -> GLuint {
    let prog = gl.program("passthrough.vert", "uniform_color.frag");
    let c = gl.ctx();
    let p = &mut context::objects(c.group).programs[obj_index(prog)];
    if offline {
        gl.mark_stage_offline(&mut p.rvs);
        gl.mark_stage_offline(&mut p.rfs);
    }
    set_table(&mut p.rvs, vs);
    set_table(&mut p.rfs, fs);
    // SAFETY: TestGl serialises the tests; no other reference to STATE is live.
    let st = unsafe { STATE.get() };
    let mut log = [0u8; INFO_LOG_SIZE];
    let ctx = c.group as usize;
    assert_eq!(build_locations(p, &mut st.building[ctx], &mut log), 0);
    st.loc_release(ctx, obj_index(prog));
    assert!(st.loc_commit(ctx, obj_index(prog)), "the pool takes the hand-built table");
    /* the hand-built layouts reach further than the linked shaders' blocks */
    p.free_uniforms();
    // SAFETY: C heap blocks the program owns from here (freed with it).
    unsafe {
        p.vs_uniforms = util::calloc(MAX_UNIFORM_DWORDS, 4) as *mut f32;
        p.fs_uniforms = util::calloc(MAX_UNIFORM_DWORDS, 4) as *mut f32;
    }
    assert!(!p.vs_uniforms.is_null() && !p.fs_uniforms.is_null());
    (p.vs_uniform_cap, p.fs_uniform_cap) = (MAX_UNIFORM_DWORDS as u16, MAX_UNIFORM_DWORDS as u16);
    let (vb, fb) = p.blocks_mut();
    vb.fill(f32::from_bits(SENTINEL));
    fb.fill(f32::from_bits(SENTINEL));
    // SAFETY: plain GL call.
    unsafe { glUseProgram(prog) };
    prog
}

/// [`fake_program`] with both stages read as the offline table's: the
/// reflection shape of `light_array_reflection` (flattened struct-array
/// rows) is only read as that for an offline stage, which a
/// `no-shader-table` build has none of until the stages are marked.
fn fake_offline_program(gl: &TestGl, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> GLuint {
    fake_program_of(gl, vs, fs, true)
}

/// The layout the setter tests run on. Offsets follow std430 as the compiler packs the block: vec3 arrays and
/// mat3 columns are vec4-strided, everything else is tight.
fn setter_program(gl: &TestGl) -> GLuint {
    let vs = std::vec![
        uni("f1", 0, 1, GL_FLOAT, 1),
        uni("v2", 2, 2, GL_FLOAT_VEC2, 1),
        uni("v3", 4, 3, GL_FLOAT_VEC3, 1),
        uni("v4", 8, 4, GL_FLOAT_VEC4, 1),
        uni("fa", 12, 4, GL_FLOAT, 4),
        uni("v2a", 16, 6, GL_FLOAT_VEC2, 3),
        uni("v3a", 24, 12, GL_FLOAT_VEC3, 3),
        uni("v4a", 36, 8, GL_FLOAT_VEC4, 2),
        uni("m2", 44, 4, GL_FLOAT_MAT2, 1),
        uni("m3", 48, 12, GL_FLOAT_MAT3, 1),
        uni("m4", 60, 16, GL_FLOAT_MAT4, 1),
        uni("m3a", 76, 24, GL_FLOAT_MAT3, 2),
        uni("m4a", 100, 32, GL_FLOAT_MAT4, 2),
        uni("i1", 132, 1, GL_INT, 1),
        uni("i2", 134, 2, GL_INT_VEC2, 1),
        uni("i3", 136, 3, GL_INT_VEC3, 1),
        uni("i4", 140, 4, GL_INT_VEC4, 1),
        uni("ia", 144, 3, GL_INT, 3),
        uni("i4a", 148, 8, GL_INT_VEC4, 2),
        uni("b1", 156, 1, GL_BOOL, 1),
    ];
    let fs = std::vec![
        uni("fonly", 0, 1, GL_FLOAT, 1),
        uni("v4", 20, 4, GL_FLOAT_VEC4, 1),
        sampler("tex", 3),
        sampler("tex7", 7)
    ];
    fake_program(gl, vs, fs)
}

fn loc(prog: GLuint, name: &str) -> GLint {
    let name = CString::new(name).unwrap();
    // SAFETY: a valid NUL-terminated name.
    unsafe { glGetUniformLocation(prog, name.as_ptr()) }
}

fn vs_bits(gl: &TestGl, prog: GLuint, off: usize, n: usize) -> Vec<u32> {
    gl.ctx().objs().programs[obj_index(prog)].vs_block()[off..off + n].iter().map(|f| f.to_bits()).collect()
}

fn fs_bits(gl: &TestGl, prog: GLuint, off: usize, n: usize) -> Vec<u32> {
    gl.ctx().objs().programs[obj_index(prog)].fs_block()[off..off + n].iter().map(|f| f.to_bits()).collect()
}

/// Bit patterns of floats, `None` standing for "left as it was".
fn bits(v: &[Option<f32>]) -> Vec<u32> {
    v.iter().map(|f| f.map_or(SENTINEL, f32::to_bits)).collect()
}

fn fbits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|f| f.to_bits()).collect()
}

fn get_iv(prog: GLuint, pname: GLenum) -> GLint {
    let mut v: GLint = -12345;
    // SAFETY: v is one GLint.
    unsafe { glGetProgramiv(prog, pname, &mut v) };
    v
}

/// glGetShaderiv of one pname (the shader mirror of [`get_iv`]).
fn shader_iv(sh: GLuint, pname: GLenum) -> GLint {
    let mut v: GLint = -12345;
    // SAFETY: v is one GLint.
    unsafe { shader::glGetShaderiv(sh, pname, &mut v) };
    v
}

fn info_log(prog: GLuint) -> String {
    let mut buf = [0x55u8; INFO_LOG_SIZE + 8];
    let mut len: GLsizei = -1;
    // SAFETY: buf holds the announced size.
    unsafe { glGetProgramInfoLog(prog, buf.len() as GLsizei, &mut len, buf.as_mut_ptr() as *mut GLchar) };
    assert_eq!(buf[len as usize], 0, "NUL right after the reported length");
    String::from_utf8(buf[..len as usize].to_vec()).unwrap()
}

/// Create a program with the two table shaders attached, not linked.
fn attached(gl: &TestGl, vs: &str, fs: &str) -> (GLuint, GLuint, GLuint) {
    let v = gl.shader(GL_VERTEX_SHADER, vs);
    let f = gl.shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        (p, v, f)
    }
}

fn attrib_loc(prog: GLuint, name: &str) -> GLint {
    let name = CString::new(name).unwrap();
    // SAFETY: a valid NUL-terminated name.
    unsafe { glGetAttribLocation(prog, name.as_ptr()) }
}

fn bind_attrib(prog: GLuint, index: GLuint, name: &str) {
    let name = CString::new(name).unwrap();
    // SAFETY: a valid NUL-terminated name.
    unsafe { glBindAttribLocation(prog, index, name.as_ptr()) }
}

/// A zeroed program/table pair for the link helpers.
fn blank() -> (Box<GlProgram>, Box<ProgLocTable>, [u8; INFO_LOG_SIZE]) {
    // SAFETY: every field of both types is valid when all-zero (the library zero-fills them the same way).
    unsafe { (Box::new(core::mem::zeroed()), Box::new(core::mem::zeroed()), [0u8; INFO_LOG_SIZE]) }
}

fn over(stage: &str, name: &str, rows: usize) -> String {
    std::format!("link error: the {stage} shader's uniforms do not fit {name} = {rows} (Appendix A packing)")
}

/// An array of `n` 2D samplers from `binding` on: `n` active samplers.
fn samplers(name: &str, binding: u8, n: u8) -> ShcUniform {
    let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, u16::from(n), GL_SAMPLER_2D, u16::from(n));
    u.binding = binding;
    u
}

/// An offline table's rows for arrays of structs, as Mesa lays them out
/// (pco's rows for such a shader): one row per member, flattened over the
/// elements, member after member. The fragment stage:
/// u_spots.spot[0].position vec3[16] @0 (64 dwords), .direction vec3[16]
/// @64, .coneAngle float[16] @128, .pcfSamples int[16] @144, u_spots.count
/// @160, u_suns.sun[0].matrices mat4[16] @164 with inner 4 (4 lights x 4
/// matrices), .direction vec3[4] @420, .shadowBias float[4] @436,
/// .dimensionsInverted vec4[4] @440, u_suns.count @456. The vertex stage:
/// u_xf.mvp and u_xf.model mat4 @0 and @16, u_xf.normalMatrix mat3 @32.
fn lit_program(gl: &TestGl) -> GLuint {
    let flat = |name: &str, off: u16, dwords: u16, ty: u32, len: u16, inner: u8| {
        let mut u = uni(name, off, dwords, ty, len);
        u.inner = inner;
        u
    };
    let vs = std::vec![
        uni("u_xf.mvp", 0, 16, GL_FLOAT_MAT4, 1),
        uni("u_xf.model", 16, 16, GL_FLOAT_MAT4, 1),
        uni("u_xf.normalMatrix", 32, 12, GL_FLOAT_MAT3, 1),
    ];
    let fs = std::vec![
        flat("u_spots.spot[0].position", 0, 64, GL_FLOAT_VEC3, 16, 1),
        flat("u_spots.spot[0].direction", 64, 64, GL_FLOAT_VEC3, 16, 1),
        flat("u_spots.spot[0].coneAngle", 128, 16, GL_FLOAT, 16, 1),
        flat("u_spots.spot[0].pcfSamples", 144, 16, GL_INT, 16, 1),
        uni("u_spots.count", 160, 1, GL_INT, 1),
        flat("u_suns.sun[0].matrices", 164, 256, GL_FLOAT_MAT4, 16, 4),
        flat("u_suns.sun[0].direction", 420, 16, GL_FLOAT_VEC3, 4, 1),
        flat("u_suns.sun[0].shadowBias", 436, 4, GL_FLOAT, 4, 1),
        flat("u_suns.sun[0].dimensionsInverted", 440, 16, GL_FLOAT_VEC4, 4, 1),
        uni("u_suns.count", 456, 1, GL_INT, 1),
    ];
    fake_program_of(gl, vs, fs, true)
}

/// The transpose flag the matrix setters take in this build. ES 3.0
/// accepts GL_TRUE; ES 2.0 has no transposing upload at all and answers
/// GL_INVALID_VALUE, so a test whose subject is some *other* error asks
/// for the flag this build takes rather than pinning GL_TRUE.
const TRANSPOSE_B: GLboolean = if crate::REPORT_ES2 { GL_FALSE_B } else { GL_TRUE_B };

/// The reflection task #46's contract describes: one flattened array per
/// struct member, named for element zero, `array_len` counting every leaf
/// and `inner` the stride within one outer index.
fn light_array_reflection() -> Vec<ShcUniform> {
    /* dwords is the member's TOTAL, as the lit material's vec3[16] at 64
     * dwords shows: a vec3 element is padded to four, a float packed to
     * one. So color is 3 x 4 = 12 dwords at 0 and atten 9 x 1 = 9 at 12. */
    let mut color = uni("u_lights[0].color", 0, 12, GL_FLOAT_VEC3, 3);
    color.inner = 1;
    let mut atten = uni("u_lights[0].atten", 12, 9, GL_FLOAT, 9);
    atten.inner = 3;
    std::vec![color, atten]
}
