// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mipmapped seamless cube map through the GL core and the V3D 7.1 table
//! (P10 / U8 of docs/notes/pre-study-rpi5.md): six 4x4 faces at level 0,
//! `glGenerateMipmap`, GL_LINEAR_MIPMAP_LINEAR, one draw. Checked: the TFU
//! jobs the table submits (one per face, IOC set), the texture record's level
//! count, cube type, layer count and layer stride, and the sampler's filters.
//! Mesa's `gl_cube` reference (tools/v3d/pi5/gl_cube.clif) has no mip chain,
//! so the record is compared with it only where the shape is the same
//! (cube type, sampler wraps); there is no Mesa reference for the chain.
//! Mesa's cube is seamless (ES 3.0), with wrap R forced to CLAMP_TO_EDGE; an
//! ES 2.0 build (report-es2) keeps GL's wraps (table71tex.rs `seamless`), so
//! there wrap R is GL's REPEAT.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_cube_mip
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_clif;
mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_clif::{bits, draws, read, tex_field};
use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, tfu_jobs, Rig};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::ffi71::V3dTfu71Job;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::table71tex::CopyInfo;

const W: GLsizei = 64;

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_CUBE: &str = "precision mediump float;\nuniform samplerCube u_a;\nvarying vec2 v_uv;\n\
                       void main() { gl_FragColor = textureCube(u_a, vec3(v_uv, 1.0)); }\n\0";

struct Gl {
    ctx: *mut GlContext,
    /// The texture record arena (the table's fifth allocation at init).
    recs: u32,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        let allocs = live_allocs();
        assert_eq!(allocs.len(), 5, "the job arenas");
        assert_eq!(allocs[4].1, table71::RECS_BYTES);
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        Gl { ctx, recs: allocs[4].0, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn program() -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, FS_CUBE));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    glUniform1i(glGetUniformLocation(prog, c"u_a".as_ptr()), 0);
    prog
}

unsafe fn quad() {
    let v: [[f32; 6]; 6] = [
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, -1.0, 0.0, 1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 1.0, 1.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
    ];
    let mut vbo: GLuint = 0;
    glGenBuffers(1, &mut vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(
        GL_ARRAY_BUFFER,
        core::mem::size_of_val(&v) as GLsizeiptr,
        v.as_ptr() as *const c_void,
        GL_STATIC_DRAW,
    );
    glVertexAttribPointer(0, 4, GL_FLOAT, 0, 24, core::ptr::null());
    glVertexAttribPointer(1, 2, GL_FLOAT, 0, 24, 16usize as *const c_void);
    glEnableVertexAttribArray(0);
    glEnableVertexAttribArray(1);
}

/// Face `f`: 4x4 RGBA, R = ramp[x], G = ramp[y], B = 16 + 40 f.
fn face_texels(f: u32) -> Vec<u8> {
    let ramp = [0u8, 0x55, 0xaa, 0xff];
    (0..16usize).flat_map(|k| [ramp[k % 4], ramp[k / 4], (16 + 40 * f) as u8, 0xff]).collect()
}

fn words_of(b: &[u8]) -> [u32; 6] {
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// The draw, checked; gives the TFU jobs, the record's layer stride (bytes)
/// and the one copy the table keeps.
fn mip_cube_draw() -> (Vec<V3dTfu71Job>, u32, CopyInfo) {
    let g = Gl::new();
    let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
    // SAFETY: the context is current.
    let (tex, smp) = unsafe {
        program();
        quad();
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_CUBE_MAP, t);
        for f in 0..6 {
            let px = face_texels(f);
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                4,
                4,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        let ks = kicks();
        assert_eq!(ks.len(), 1, "one job: {:?}", log_lines());
        (words_of(ks[0].at(g.recs, 24)), words_of(ks[0].at(g.recs + 24, 24)))
    };
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));

    // one TFU job per face, each with IOC set
    let jobs = tfu_jobs();
    assert_eq!(jobs.len(), 6, "a TFU job per face: {:?}", log_lines());
    for (i, j) in jobs.iter().enumerate() {
        assert_ne!(j.ioc, 0, "face {i}: IOC is set");
    }
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "{copies:?}");

    // the record: cube type, 4x4x6, full level count (4x4 -> 3 levels), stride
    let f = |n: &str| {
        let (s, w) = tex_field(&xml, n);
        bits(&tex, s, w)
    };
    let mesa = draws();
    let r = mesa[0].tex;
    let mf = |n: &str| {
        let (s, w) = tex_field(&xml, n);
        bits(&r, s, w)
    };
    assert_eq!(f("Texture type"), mf("Texture type"), "cube type");
    assert_eq!((f("Image Width"), f("Image Height"), f("Image Depth")), (4, 4, 6));
    assert_eq!(f("Max Level") + 1, 3, "the full level count of 4x4: {tex:x?}");
    assert_ne!(f("Array Stride (64-byte aligned)"), 0, "a cube stride: {tex:x?}");
    let mut want = mesa[0].smp;
    if cfg!(feature = "report-es2") {
        // SAMPLER_STATE "Wrap R" (bits 54..56): Mesa's 1 (CLAMP), GL's 0 (REPEAT)
        assert_eq!(bits(&want, 54, 3), 1, "Mesa's seamless wrap R");
        want[1] &= !(7 << (54 - 32));
    }
    assert_eq!(smp[1..], want[1..], "sampler wraps etc. as Mesa's cube sampler: {smp:x?}");
    (jobs, f("Array Stride (64-byte aligned)") * 64, copies[0])
}

/// `glGenerateMipmap` on a cube map: a TFU job per face with IOC set, the
/// chain kept in the copy the draw samples (one copy), and the draw's record
/// carrying the full level count, the cube type and a layer stride.
#[test]
fn a_mipmapped_cube_draw_runs_a_tfu_job_per_face() {
    mip_cube_draw();
}

/// Each face's job reads and writes that face's level 0 in the sampled copy
/// (IIA = IOA, Mesa's `v3d_layer_offset(base, face)`): the faces lie one
/// record layer stride apart, and every job is the same but for its address.
#[test]
fn each_face_job_makes_the_levels_of_its_own_face() {
    let (jobs, stride, copy) = mip_cube_draw();
    assert!(copy.chain && !copy.dead, "the copy holds the TFU's chain: {copy:?}");
    assert_ne!(stride, 0);
    let face0 = jobs[0].iia;
    for (f, j) in jobs.iter().enumerate() {
        assert_eq!(j.iia, j.ioa, "face {f}: the chain is made in place");
        assert_eq!(j.iia, face0 + f as u32 * stride, "face {f}: at its layer stride");
        let same = V3dTfu71Job { iia: face0, ioa: face0, ..*j };
        assert_eq!(same, jobs[0], "face {f}: only the address differs");
    }
    // the last face's level 0 lies inside the copy
    let end = jobs[5].iia - copy.gpu;
    assert!((end as usize) < copy.bytes, "face 5 at {end:#x} of {:#x} bytes", copy.bytes);
}
