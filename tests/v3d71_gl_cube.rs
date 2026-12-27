// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A seamless cube map drawn through the GL core and the V3D 7.1 table
//! (P10 / U8 of docs/notes/pre-study-rpi5.md), the texture and sampler state
//! of the job checked against Mesa's `gl_cube` reference
//! (tools/v3d/pi5/gl_cube.clif).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_cube
//! ```
//!
//! The GL calls are tools/v3d/pi5/src/gl_shapes.py `cube`: six 4x4 GL_RGBA
//! faces at level 0 (R = ramp of x, G = ramp of y, B = 16 + 40 * face),
//! wrap S/T CLAMP_TO_EDGE, drawn with NEAREST and then LINEAR filters. The
//! draws go through `yakogl_backend_v3d71` (tests/v3d71_table_rig). Checked,
//! for both draws: the texture record's words equal Mesa's, base address
//! apart (it is the table's copy; Cb/Cr pointers are the copy >> 6), words 1-3;
//! and the sampler record equals Mesa's whole. The words of
//! `v3d71_cube.rs`'s UNCARRIED list (UIF XOR disable, flips, chroma offsets,
//! Cb/Cr pointers, Pad) are checked in the job as Mesa's values: the C packer
//! v3d_tex71.c writes them. The record has no seamless bit on 7.1 (the cube
//! type is the whole of it); the sampler's wraps are CLAMP_TO_EDGE as Mesa's
//! state tracker forces. The copy holds six 64-byte faces.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// Out of an ES 2.0 build: a seamless cube map is ES 3.0 behaviour (an ES 2.0 context samples cube faces unseamed).
#![cfg(not(feature = "report-es2"))]

mod v3d71_clif;
mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_clif::{bits, draws, read, tex_field};
use v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with, rig, Rig};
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
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

const W: GLsizei = 64;
/// The BO address of the cube's buffer in the reference.
const BO: u32 = 0xd000;

/// The fields `v3d71_cube.rs` lists as UNCARRIED by texture71 (Mesa's values
/// for this cube; the C packer writes them).
const UNCARRIED: [(&str, u32); 8] = [
    ("UIF XOR disable", 0),
    ("Flip texture X Axis", 0),
    ("Flip texture Y Axis", 0),
    ("Chroma offset x", 1),
    ("Chroma offset y", 1),
    ("texture base pointer Cb", BO >> 6),
    ("texture_base pointer_Cr", BO >> 6),
    ("Pad", 0),
];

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

/// Face `f` of `cube`: 4x4 RGBA, R = ramp[x], G = ramp[y], B = 16 + 40 f.
fn face_texels(f: u32) -> Vec<u8> {
    let ramp = [0u8, 0x55, 0xaa, 0xff];
    (0..16usize).flat_map(|k| [ramp[k % 4], ramp[k / 4], (16 + 40 * f) as u8, 0xff]).collect()
}

fn words_of(b: &[u8]) -> [u32; 6] {
    core::array::from_fn(|i| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// One cube draw with `filter`; returns (texture words, sampler words,
/// copy address, copy bytes) of the job it made.
unsafe fn cube_draw(g: &Gl, filter: GLenum, upload: bool) -> ([u32; 6], [u32; 6]) {
    if upload {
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
    }
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, filter as GLint);
    glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, filter as GLint);
    let before = kicks().len();
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    let ks = kicks();
    assert_eq!(ks.len(), before + 1, "one job per draw");
    let k = &ks[before];
    (words_of(k.at(g.recs, 24)), words_of(k.at(g.recs + 24, 24)))
}

#[test]
fn a_seamless_cube_draw_has_mesas_texture_and_sampler_state() {
    let g = Gl::new();
    let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
    let mesa = draws();
    assert_eq!(mesa.len(), 12);
    // SAFETY: the context is current.
    let (tex_n, smp_n, tex_l, smp_l) = unsafe {
        program();
        quad();
        let (tn, sn) = cube_draw(&g, GL_NEAREST, true);
        let (tl, sl) = cube_draw(&g, GL_LINEAR, false);
        (tn, sn, tl, sl)
    };
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));

    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "one copy of the six faces: {copies:?}");
    let copy = copies[0];
    assert_eq!(copy.bytes, 6 * 64, "six 64-byte faces");

    for (tex, smp, want_smp) in [(tex_n, smp_n, mesa[0].smp), (tex_l, smp_l, mesa[1].smp)] {
        let r = mesa[0].tex;
        // the sampler record is Mesa's whole (NEAREST, LINEAR; wraps CLAMP)
        assert_eq!(smp, want_smp, "sampler record");
        // the texture record: everything but the base pointer's address
        assert_eq!(tex[0] & 0x3f, r[0] & 0x3f, "flag bits below the base pointer");
        assert_eq!(tex[0] & !0x3f, copy.gpu, "the base is the copy's level 0");
        assert_eq!(tex[1..4], r[1..4], "stride, size, levels, swizzle, type, transfer");
        // the words texture71 does not carry hold Mesa's values in the job
        for (n, v) in UNCARRIED {
            // Mesa's Cb/Cr pointers are its BO's address >> 6; ours the copy's
            let v = if v == BO >> 6 { copy.gpu >> 6 } else { v };
            let (s, w) = tex_field(&xml, n);
            assert_eq!(bits(&tex, s, w), v, "{n}");
        }
        // seamless: the cube type, six layers, a 64-byte face stride
        let f = |n: &str| {
            let (s, w) = tex_field(&xml, n);
            bits(&tex, s, w)
        };
        assert_eq!((f("Image Width"), f("Image Height"), f("Image Depth")), (4, 4, 6));
        assert_eq!(f("Array Stride (64-byte aligned)"), 1);
        assert_eq!(f("Texture type"), bits(&r, tex_field(&xml, "Texture type").0, tex_field(&xml, "Texture type").1));
    }
    assert_ne!(copy.base_gpu, 0, "the cube, not the stand-in");
}
