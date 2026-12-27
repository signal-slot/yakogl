// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 table's one texture path (src/v3d/table71.rs, `mod tex`): what
//! a product `gpu-v3d71` build records for a textured draw and for
//! `glGenerateMipmap` is what tests/v3d71_table_tex.rs pins, because there
//! is no second path to take.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_table_tex_product
//! ```
//!
//! A product image has no `host-test`, and this test cannot run without it
//! (the OSAL and the C builders are tests/v3d71_table_rig/mod.rs's). So it
//! checks two things that together say the image records the same:
//!
//! * the source: table71.rs has one `mod tex`, under no `cfg`, and inside it
//!   `host-test` gates only what a test reads back (the copies' list, the
//!   TFU counts, the sampled copies of a kick), never a function of the
//!   recording path; no build has a "no textures" refusal;
//! * the path: an untextured and a textured draw queued together are one
//!   job whose texture and sampler records are the ones texture71 and
//!   sampler71 compose at the copy's address, and `sampled_by` names that
//!   copy; `glGenerateMipmap` is one TFU job over the copy's level 0, and
//!   the draw after it samples the chain's copy with the record's base at
//!   that level.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

mod v3d71_table_rig;

use std::ffi::c_void;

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
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::{texfill71, texglue71, texture71};

const W: GLsizei = 64;

/* The sources the first test reads are compiled in, so the binary is built
 * again when one changes and the test cache needs no path for them. */
const TABLE71_RS: &str = include_str!("../src/v3d/table71.rs");
const TABLE71TEX_RS: &str = include_str!("../src/v3d/table71tex.rs");
const GLUE71_RS: &str = include_str!("../src/v3d/glue71.rs");

/* ---- the source: one texture module, the same in every build ------------------------- */

/// What `host-test` may gate inside `mod tex`: only what a test reads back.
const TEST_ONLY: [&str; 7] = [
    "use crate::v3d::table71tex::CopyInfo;",
    "type Sampled",
    "const SAMPLED",
    "pub(super) fn note_job",
    "pub fn texture_copies",
    "pub fn tfu_counts",
    "pub fn sampled_by",
];

/// The lines of `mod tex`'s body in table71.rs, and the line before `mod tex`.
fn mod_tex(src: &str) -> (Vec<&str>, &str) {
    let lines: Vec<&str> = src.lines().collect();
    let starts: Vec<usize> =
        lines.iter().enumerate().filter(|(_, l)| l.trim() == "mod tex {").map(|(i, _)| i).collect();
    assert_eq!(starts.len(), 1, "table71.rs has one `mod tex`, found at lines {starts:?}");
    let at = starts[0];
    let indent = lines[at].len() - lines[at].trim_start().len();
    let close = format!("{}}}", " ".repeat(indent));
    let end = lines[at..].iter().position(|l| *l == close).expect("the end of `mod tex`") + at;
    (lines[at + 1..end].to_vec(), lines[at - 1])
}

#[test]
fn table71_has_one_texture_module_for_every_build() {
    let (body, before) = mod_tex(TABLE71_RS);
    assert!(!before.trim_start().starts_with("#["), "`mod tex` is under an attribute: {before}");
    for (i, l) in body.iter().enumerate() {
        let t = l.trim();
        /* `cfg_attr(.., allow(dead_code))` gates nothing */
        if !t.starts_with("#[cfg(") && !t.starts_with("#![cfg(") {
            continue;
        }
        let item = body[i + 1..].iter().map(|l| l.trim()).find(|l| !l.starts_with("#[") && !l.starts_with("//"));
        let item = item.expect("an item after the attribute");
        if t.contains("not(feature = \"host-test\")") {
            /* the product side of a test-only item: the same names */
            assert!(TEST_ONLY.iter().any(|p| item.starts_with(p)), "a product-only item in `mod tex`: {t} {item}");
            continue;
        }
        assert!(
            TEST_ONLY.iter().any(|p| item.starts_with(p)),
            "`mod tex` gates part of the recording path: {t} {item}"
        );
    }
    /* the recording path's own functions are there */
    for f in ["fn textures(", "fn draw_tex<", "fn job_tex(", "fn dry_job(", "unsafe fn generate_mipmap("] {
        assert!(body.iter().any(|l| l.contains(f)), "`mod tex` has no `{f}`");
    }
    /* no build refuses textures as such */
    for (file, src) in [("table71.rs", TABLE71_RS), ("table71tex.rs", TABLE71TEX_RS), ("glue71.rs", GLUE71_RS)] {
        assert!(!src.contains("REF_NO_TEXTURES"), "{file} names REF_NO_TEXTURES");
    }
}

/* ---- the GL side ---------------------------------------------------------------------- */

const VS: &str = "attribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_uv; }\n\0";
const FS_PLAIN: &str = "precision mediump float;\nvarying vec2 v_uv;\n\
                        void main() { gl_FragColor = vec4(v_uv, 0.0, 1.0); }\n\0";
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
        let allocs = live_allocs();
        let recs = allocs.iter().find(|a| a.1 == table71::RECS_BYTES).expect("the record arena").0;
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        Gl { ctx, recs, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// Compile and link `fs` with [`VS`] and use it.
unsafe fn program(fs: &str) -> GLuint {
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
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
    prog
}

/// A full-screen quad: position, uv.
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

/// A 64x64 RGBA8 2D texture on the active unit, minified by `filter`.
unsafe fn tex2d(filter: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let px: Vec<u8> = (0..(W * W) as u32).flat_map(|i| [(i & 0xff) as u8, (i >> 8) as u8, 7, 0x80]).collect();
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filter as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

fn no_errors(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

fn word0(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

/* ---- the path ------------------------------------------------------------------------- */

/// One queue with an untextured and a textured draw: one job, the textured
/// draw's records in it, and the job samples the one copy.
#[test]
fn an_untextured_and_a_textured_draw_are_one_job_with_the_copys_records() {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        quad();
        program(FS_PLAIN);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        let p = program(FS_TEX);
        glUniform1i(glGetUniformLocation(p, c"u_a".as_ptr()), 0);
        tex2d(GL_NEAREST);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    no_errors("the two draws");
    let ks = kicks();
    assert_eq!(ks.len(), 1, "both draws are one job: {:?}", log_lines());
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = copies[0];
    assert!(!copy.dead && !copy.chain);
    assert_eq!(table71::sampled_by(1), Some(vec![copy.gpu]));
    assert!(ks[0].live.iter().any(|&(a, len)| copy.gpu >= a && ((copy.gpu - a) as usize) < len), "the copy was live");

    /* the records, as tests/v3d71_table_tex.rs pins them: what texture71 and
     * sampler71 compose at the copy's address, packed by v3d_tex71.c */
    let t = texglue71::GlTexBind71::tex2d(texglue71::GLES_TEXFMT_RGBA8, 64, 64, 1, copy.gpu);
    let s = texglue71::GlSampler71::filters(false, false, 0);
    let glued = texglue71::glue(&t, &s, 71, 10).unwrap();
    let f = texfill71::fill(&glued.tex, &glued.sampler).unwrap();
    let (mut tex, mut smp) = ([0u8; 24], [0u8; 24]);
    // SAFETY: 24-byte outputs, live structs.
    unsafe {
        assert!(v3d71_table_rig::v3d_tex71_pack_state(tex.as_mut_ptr(), &f.state));
        assert!(v3d71_table_rig::v3d_tex71_pack_sampler(smp.as_mut_ptr(), &f.sampler));
    }
    assert_eq!(ks[0].at(g.recs, 24), tex, "the texture record at the arena's start");
    assert_eq!(ks[0].at(g.recs + 24, 24), smp, "the sampler record after it");
    assert_eq!(tfu_jobs().len(), 0, "no TFU job without glGenerateMipmap");
}

/// glGenerateMipmap is one TFU job over the copy's level 0, and the draw
/// after it samples that copy.
#[test]
fn generate_mipmap_is_one_tfu_job_and_the_draw_samples_its_copy() {
    let g = Gl::new();
    // SAFETY: the context is current.
    unsafe {
        quad();
        let p = program(FS_TEX);
        glUniform1i(glGetUniformLocation(p, c"u_a".as_ptr()), 0);
        tex2d(GL_NEAREST_MIPMAP_NEAREST);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    no_errors("glGenerateMipmap");
    let jobs = tfu_jobs();
    assert_eq!(jobs.len(), 1, "one TFU job makes the chain: {:?}", log_lines());
    let copies = table71::texture_copies();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].chain, "the chain is the copy's");
    let layout = texture71::layout(64, 64, 7, 4, 1).unwrap();
    let level0 = copies[0].gpu + layout.slices[0].offset;
    assert_eq!((jobs[0].iia, jobs[0].ioa), (level0, level0), "the job reads and writes the copy");
    assert_eq!(jobs[0].ioc, 0x0008_6061, "Mesa's gl_mipgen IOC: DIMTW 1, NUMMM 6, FORMAT 6, STRIDE 8");
    assert_eq!(kicks().len(), 0, "nothing was drawn yet");

    // SAFETY: the context is current.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    no_errors("the mipmapped draw");
    let after = table71::texture_copies();
    assert_eq!(after.len(), 1, "no second copy: {after:?}");
    assert_eq!(after[0].gpu, copies[0].gpu);
    let ks = kicks();
    assert_eq!(ks.len(), 1);
    assert_eq!(table71::sampled_by(1), Some(vec![after[0].gpu]));
    assert_eq!(table71::tfu_counts(), (1, 0));
    assert_eq!(word0(ks[0].at(g.recs, 24)) & !0x3f, level0, "the record's base is the chain's level 0");
}
