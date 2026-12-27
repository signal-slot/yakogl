// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex texture fetch on V3D 7.1 (vtf71): a vertex-stage texture binding
//! flows `GlesDraw::vs_textures` -> table71's `bind_stage` (`[vs_l, cs_l]`)
//! -> glue71's `TexInputs::vs` -> fill71's `DrawTmu::vs`, and the vertex
//! (and coordinate) shader's uniform stream carries the texture's TMU
//! config words. The compiler needs nothing for it (src/shaderc's
//! `select.rs` emits the TMU sequence in both stages); this pins the flow.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_vs_texture_flow
//! ```
//!
//! Checked:
//!
//! * glue71: `ops_textured` hands the table's `vs` list to `DrawTmu::vs`
//!   and its `fs` list to `DrawTmu::fs`, per stage, for a vertex-only, a
//!   fragment-only and a both-stages draw; a table that names a unit the
//!   stage does not bind is refused by name;
//! * the table, driven through the GL core with `yakogl_backend_v3d71` as
//!   `g_backend` (the rig of tests/v3d71_table_rig): a vertex shader that
//!   calls `texture2DLod` gives one TMU config word pair (P0 at the texture
//!   record, P1 at the sampler record) in the vertex stream, a second one
//!   in the coordinate stream when the fetched value reaches `gl_Position`
//!   (a value only a varying reads is dead in the coordinate shader), and
//!   none in the fragment stream (v3d_job71 writes a
//!   TMU word only from a non-empty `vs_tmu` table, so the words in the
//!   job's memory show that `DrawTmu::vs` carried the binding); a fragment
//!   only draw is the opposite.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with, rig, Rig};
use yakogl::backend::{self, *};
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
use yakogl::v3d::{ffi71, fill71, glue71, record71, texuni71};

const W: GLsizei = 64;

/* ---- glue71 -> fill71::DrawTmu ------------------------------------------------------ */

const G_RT: u32 = 0x3000;
const G_VTX: u32 = 0xe000;
const G_TEX: u32 = 0xf000;
const G_ZS: u32 = 0x200_0000;
const SIZE: u32 = 64;

fn bind(unit: u8) -> GlesTextureBind {
    let mut t = GlesTextureBind::ZERO;
    t.unit = unit;
    t.format = GLES_TEXFMT_RGBA8;
    t.type_ = GLES_TEXTYPE_2D;
    t.layers = 1;
    t.base_gpu = u64::from(G_TEX);
    (t.width, t.height, t.stride_texels, t.bytes) = (SIZE, SIZE, SIZE, SIZE * SIZE * 4);
    t.mip_levels = 1;
    t.content_gen = 1;
    t
}

/// A draw of the 64x64 window with a position and a uv attribute, sampling
/// unit 0 in the fragment stage (`fs`) and/or in the vertex stage (`vs`).
fn draw(fs: bool, vs: bool) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = u64::from(G_RT);
    (d.target_w, d.target_h) = (SIZE, SIZE);
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8;
    d.targets[0] = GlesDrawTarget { gpu: u64::from(G_RT), w: SIZE, h: SIZE, format: 0, out_shift: 0 };
    d.num_targets = 1;
    d.samples = 1;
    d.viewport = [0, 0, SIZE as i32, SIZE as i32];
    d.depth_range = [0.0, 1.0];
    (d.ds_persist, d.ds_id, d.depth_id, d.stencil_id) = (true, 1, 1, 1);
    (d.ds_w, d.ds_h) = (SIZE, SIZE);
    (d.color_write, d.color_mask) = (true, 0xf);
    (d.depth_func, d.depth_write) = (GLES_CMP_LESS, true);
    (d.stencil_func, d.stencil_back_func) = (GLES_CMP_ALWAYS, GLES_CMP_ALWAYS);
    (d.stencil_cmp_mask, d.stencil_back_cmp_mask) = (0xff, 0xff);
    (d.stencil_write_mask, d.stencil_back_write_mask) = (0xff, 0xff);
    d.line_width = 1.0;
    d.prim = GLES_PRIM_TRIANGLES;
    (d.index_count, d.instance_count) = (6, 1);
    for (k, (comps, off)) in [(4u8, 0u32), (2, 16)].into_iter().enumerate() {
        let mut a = GlesAttrib::ZERO;
        (a.vi_reg, a.components, a.format) = (k as u8, comps, GLES_ATTRIBF_FLOAT32);
        (a.stride, a.offset, a.buffer_gpu) = (24, off, u64::from(G_VTX));
        a.buffer_bytes = 6 * 24u64;
        d.attribs[k] = a;
    }
    d.num_attribs = 2;
    if fs {
        d.textures[0] = bind(0);
        d.num_textures = 1;
    }
    if vs {
        d.vs_textures[0] = bind(0);
        d.num_vs_textures = 1;
    }
    d
}

fn tmu(unit: u32, tex_state: u32, sampler: u32) -> ffi71::V3dJob71Tmu {
    ffi71::V3dJob71Tmu { unit, tex_state, sampler, width: SIZE, height: SIZE, depth: 1, array_size: 1 }
}

/// What `glue` returns: the fragment units, the vertex units and the vertex
/// entries' `tex_state` words, one `Vec<u32>` each.
type GlueWords = (Vec<u32>, Vec<u32>, Vec<u32>);

/// `glue71::ops_textured` of `d` with the tables `fs` and `vs`: the draw's
/// one `DrawTmu` as (fragment units, vertex units).
fn glue(d: &GlesDraw, fs: &[ffi71::V3dJob71Tmu], vs: &[ffi71::V3dJob71Tmu]) -> Result<GlueWords, fill71::Refusal> {
    let f = glue71::frame(d, glue71::DsPlace { gl_format: None, address: G_ZS, memory_format: 4, height_in_ub: 8 })
        .unwrap();
    let attrs = glue71::attrs(d, &[]).unwrap();
    let program = fill71::Program {
        desc: record71::DrawDesc::default(),
        cs_reads: [0; yakogl::v3d::attr71::MAX_ATTRS],
        vs_reads: [0; yakogl::v3d::attr71::MAX_ATTRS],
        cs_vcm_cache_size: 0,
        vs_vcm_cache_size: 0,
        separate_segments: false,
        varyings: fill71::VaryingFlags::default(),
        discards: false,
        fs_uniforms: &[],
        vs_uniforms: &[],
        cs_uniforms: &[],
    };
    let input = glue71::DrawInputs {
        program: &program,
        attrs: &attrs,
        vs_words: &[],
        fs_words: &[],
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let t = glue71::ops_textured(d, &f, Some(&input), &glue71::TexInputs { fs, vs })?;
    assert_eq!(t.tmu.len(), 1, "one DrawTmu for the one draw");
    let units = |v: &[ffi71::V3dJob71Tmu]| v.iter().map(|t| t.unit).collect::<Vec<_>>();
    let tex_state = t.tmu[0].vs.iter().map(|t| t.tex_state).collect();
    Ok((units(t.tmu[0].fs), units(t.tmu[0].vs), tex_state))
}

#[test]
fn a_vertex_only_binding_reaches_drawtmu_vs() {
    let vs = [tmu(0, 0x4000, 0x4020)];
    let (fs_units, vs_units, tex_state) = glue(&draw(false, true), &[], &vs).expect("a vertex-only sampling draw");
    assert!(fs_units.is_empty(), "no fragment binding");
    assert_eq!(vs_units, [0], "DrawTmu.vs carries the vertex binding");
    assert_eq!(tex_state, [0x4000], "the entry is the table's, whole");
}

#[test]
fn a_fragment_only_binding_reaches_drawtmu_fs_and_leaves_vs_empty() {
    let fs = [tmu(0, 0x4000, 0x4020)];
    let (fs_units, vs_units, _) = glue(&draw(true, false), &fs, &[]).expect("a fragment-only sampling draw");
    assert_eq!(fs_units, [0]);
    assert!(vs_units.is_empty(), "DrawTmu.vs stays empty");
}

#[test]
fn both_stages_keep_their_own_tables() {
    let fs = [tmu(0, 0x4000, 0x4020)];
    let vs = [tmu(0, 0x5000, 0x5020)];
    let (f, v, tex_state) = glue(&draw(true, true), &fs, &vs).expect("both stages sample");
    assert_eq!((f, v), (vec![0], vec![0]));
    assert_eq!(tex_state, [0x5000], "the vertex table is the vertex binding's own");
}

#[test]
fn a_vertex_table_that_is_not_the_bindings_is_refused_by_name() {
    let own = |e: fill71::Refusal| {
        assert_eq!(e.module, "glue71", "{}", e.reason);
        assert!(glue71::GLUE71_TEX_REFUSALS.contains(&e.reason.as_str()), "{}", e.reason);
    };
    /* the draw binds unit 0 in the vertex stage: no table, or one for unit 1 */
    own(glue(&draw(false, true), &[], &[]).unwrap_err());
    own(glue(&draw(false, true), &[], &[tmu(1, 0x4000, 0x4020)]).unwrap_err());
    /* a vertex table for a draw that binds nothing in the vertex stage */
    own(glue(&draw(true, false), &[tmu(0, 0x4000, 0x4020)], &[tmu(0, 0x4000, 0x4020)]).unwrap_err());
}

/* ---- the table: the words in the job's memory --------------------------------------- */

const VS_PLAIN: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                        void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
/// Samples in the vertex stage only.
const VS_LOD: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nuniform sampler2D u_v;\nvarying vec4 v_c;\n\
                      void main() { gl_Position = a_pos; v_c = texture2DLod(u_v, a_uv, 0.0); }\n\0";
/// The fetched value moves `gl_Position`: the coordinate shader samples too.
const VS_LOD_POS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nuniform sampler2D u_v;\nvarying vec4 v_c;\n\
                      void main() { v_c = texture2DLod(u_v, a_uv, 0.0); gl_Position = a_pos + v_c * 0.01; }\n\0";
const FS_VARY: &str = "precision mediump float;\nvarying vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n\0";
/// Samples in the fragment stage only.
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                      void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";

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
        let allocs = v3d71_table_rig::live_allocs();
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

/// Link `vs` and `fs`; `sampler` is bound to unit 0.
unsafe fn program(vs: &str, fs: &str, sampler: &str) {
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
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    let n = std::ffi::CString::new(sampler).unwrap();
    glUniform1i(glGetUniformLocation(prog, n.as_ptr()), 0);
}

/// A full-screen quad (position, uv) and a 64x64 RGBA8 NEAREST texture on
/// unit 0.
unsafe fn quad_and_texture() {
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
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let px: Vec<u8> = (0..W * W).flat_map(|i| [(i & 0xff) as u8, (i >> 8) as u8, 7, 0x80]).collect();
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
}

/// The TMU config words of the one job, counted by kind over its memory:
/// (P0 words naming the texture record at `recs`, P1 words naming the
/// sampler record at `recs + 24`). A stream word is the record's address
/// with the config's field bits below it (texuni71).
fn tmu_words(recs: u32) -> (usize, usize) {
    let ks = kicks();
    assert_eq!(ks.len(), 1, "one job: {:?}", log_lines());
    let words = ks[0].mem().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c));
    let (mut p0, mut p1) = (0, 0);
    for w in words {
        /* P0: the 32-aligned texture record and its 4 field bits; P1: the
         * 8-aligned sampler record and its 3 */
        p0 += usize::from(w & !(texuni71::TEX_STATE_ALIGN - 1) == recs && w & 0x10 == 0);
        p1 += usize::from(w & !(texuni71::SAMPLER_STATE_ALIGN - 1) == recs + 24);
    }
    (p0, p1)
}

/// Draw the quad once and return the TMU words of the job.
fn run(vs: &str, fs: &str, sampler: &str) -> (usize, usize) {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        program(vs, fs, sampler);
        quad_and_texture();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
    }
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));
    assert_eq!(table71::texture_copies().len(), 1, "the binding was sampled through one copy");
    tmu_words(g.recs)
}

#[test]
fn a_vertex_only_sampling_draw_puts_the_tmu_words_in_the_vertex_stream() {
    /* the fragment shader reads no texture, so the one pair is the vertex
     * shader's; the coordinate shader does not need the varying */
    assert_eq!(run(VS_LOD, FS_VARY, "u_v"), (1, 1));
}

#[test]
fn a_vertex_texture_that_moves_gl_position_is_sampled_by_the_coordinate_shader_too() {
    /* table71's bind_stage reads `[vs_l, cs_l]`: one pair per stream */
    assert_eq!(run(VS_LOD_POS, FS_VARY, "u_v"), (2, 2));
}

#[test]
fn a_fragment_only_sampling_draw_puts_the_tmu_words_in_the_fragment_stream_alone() {
    let (p0, p1) = run(VS_PLAIN, FS_TEX, "u_a");
    assert_eq!((p0, p1), (1, 1), "one P0 and one P1, the fragment stream's");
}
